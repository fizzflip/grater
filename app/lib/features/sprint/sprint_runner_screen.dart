import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';
import 'answer_review_screen.dart';
import 'sprint_summary_screen.dart';

class _SavedAttempt {
  final int? mcqSelected;
  final int msqMask;
  final String natText;
  final String itemId;
  final String confidence;
  final String qType;
  final int? marks;
  final String topicTitle;
  final Duration elapsed;
  final rust_api.AttemptVerdictDto verdict;
  final String? taggedError;
  final bool showSolution;

  const _SavedAttempt({
    required this.mcqSelected,
    required this.msqMask,
    required this.natText,
    required this.itemId,
    required this.confidence,
    required this.qType,
    required this.marks,
    required this.topicTitle,
    required this.elapsed,
    required this.verdict,
    required this.taggedError,
    required this.showSolution,
  });

  _SavedAttempt copyWith({String? taggedError, bool? showSolution}) =>
      _SavedAttempt(
        mcqSelected: mcqSelected,
        msqMask: msqMask,
        natText: natText,
        itemId: itemId,
        confidence: confidence,
        qType: qType,
        marks: marks,
        topicTitle: topicTitle,
        elapsed: elapsed,
        verdict: verdict,
        taggedError: taggedError ?? this.taggedError,
        showSolution: showSolution ?? this.showSolution,
      );
}

String _formatUserSelection({
  required String qType,
  required bool isSkipped,
  required int? mcqSelected,
  required int msqMask,
  required String natText,
}) {
  if (isSkipped) return 'Skipped';
  if (qType == 'MCQ' && mcqSelected != null) {
    return 'Option ${String.fromCharCode(65 + mcqSelected)}';
  }
  if (qType == 'MSQ' && msqMask != 0) {
    final letters = <String>[
      for (var i = 0; i < 4; i++)
        if (((msqMask >> i) & 1) == 1) String.fromCharCode(65 + i),
    ];
    final prefix = letters.length == 1 ? 'Option' : 'Options';
    return '$prefix ${letters.join(', ')}';
  }
  if (qType == 'NAT') {
    final trimmed = natText.trim();
    return trimmed.isEmpty ? '—' : trimmed;
  }
  return '—';
}

class SprintRunnerScreen extends ConsumerStatefulWidget {
  final List<String> questionIds;
  final int initialIndex;
  final bool isActive;
  const SprintRunnerScreen({
    super.key,
    required this.questionIds,
    this.initialIndex = 0,
    this.isActive = true,
  });

  @override
  ConsumerState<SprintRunnerScreen> createState() => _SprintRunnerScreenState();
}

class _SprintRunnerScreenState extends ConsumerState<SprintRunnerScreen>
    with WidgetsBindingObserver {
  int _index = 0;
  int _loadSeq = 0;
  String? _activeSessionId;
  bool _sessionFinished = false;
  rust_api.QuestionDetailDto? _q;
  List<Map<String, dynamic>>? _promptImages;
  List<Map<String, dynamic>>? _promptText;
  List<Map<String, dynamic>>? _solutionBlocks;
  List<String>? _optionLabels;
  final Stopwatch _watch = Stopwatch();
  Duration _frozenElapsed = Duration.zero;
  Timer? _tickTimer;
  bool _appResumed = true;
  int? _mcqSelected;
  int _msqMask = 0;
  final TextEditingController _natCtrl = TextEditingController();
  String _confidence = 'SURE';
  bool _showSolution = false;
  bool _submitting = false;
  rust_api.AttemptVerdictDto? _verdict;
  String? _taggedError;
  String? _error;
  final Map<String, _SavedAttempt> _savedAttempts = {};

  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _index = _clampedInitialIndex();
    _loadCurrent();
  }

  int _clampedInitialIndex() {
    if (widget.questionIds.isEmpty) return 0;
    return widget.initialIndex.clamp(0, widget.questionIds.length - 1);
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final resumed = state == AppLifecycleState.resumed;
    if (_appResumed == resumed) return;
    _appResumed = resumed;
    if (resumed) {
      _resumeTimer();
    } else {
      _stopTimer();
    }
  }

  @override
  void didUpdateWidget(covariant SprintRunnerScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    // AppShell mounts SprintRunnerScreen inside an IndexedStack, so launching
    // a new daily sprint, queue item, or topic drill updates props in place.
    final queueChanged = !listEquals(oldWidget.questionIds, widget.questionIds);
    final indexChanged = oldWidget.initialIndex != widget.initialIndex;
    if (queueChanged) {
      _savedAttempts.clear();
      _activeSessionId = null;
      _sessionFinished = false;
      _index = _clampedInitialIndex();
      _loadCurrent();
    } else if (indexChanged) {
      final target = _clampedInitialIndex();
      if (target != _index) {
        _index = target;
        _loadCurrent();
      }
    } else if (oldWidget.isActive != widget.isActive) {
      if (widget.isActive) {
        _resumeTimer();
      } else {
        _stopTimer();
      }
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _stopTimer();
    _natCtrl.dispose();
    super.dispose();
  }

  bool _isReadOnly(rust_api.QuestionDetailDto q) =>
      !q.gradeable || q.deprecated2027;

  bool _hasOptionText(rust_api.QuestionDetailDto q) =>
      q.optionsJson != null && q.optionsJson!.trim().isNotEmpty;

  void _startTickTimer() {
    _tickTimer?.cancel();
    _tickTimer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  void _startTimer() {
    _stopTimer();
    _watch.reset();
    _frozenElapsed = Duration.zero;
    if (widget.isActive && _appResumed) {
      _watch.start();
      _startTickTimer();
    }
  }

  void _resumeTimer() {
    final q = _q;
    if (_tickTimer == null &&
        widget.isActive &&
        _appResumed &&
        q != null &&
        !_isReadOnly(q) &&
        _verdict == null &&
        !_submitting) {
      _watch.start();
      _startTickTimer();
    }
  }

  void _stopTimer() {
    _tickTimer?.cancel();
    _tickTimer = null;
    _watch.stop();
  }

  Duration get _displayElapsed =>
      _verdict != null ? _frozenElapsed : _watch.elapsed;

  void _cacheQuestionAst(rust_api.QuestionDetailDto q) {
    final split = splitPromptAst(q.promptAst);
    _promptImages = split.images;
    _promptText = split.rest;
    _solutionBlocks = decodeAstBlocks(q.solutionAst);
    _optionLabels = decodeOptionLabels(q.optionsJson, questionId: q.id);
  }

  Future<void> _loadCurrent({bool forceFresh = false}) async {
    final seq = ++_loadSeq;
    _stopTimer();
    setState(() {
      _q = null;
      _promptImages = null;
      _promptText = null;
      _solutionBlocks = null;
      _optionLabels = null;
      _verdict = null;
      _error = null;
      _taggedError = null;
      _showSolution = false;
      _submitting = false;
      _mcqSelected = null;
      _msqMask = 0;
      _natCtrl.clear();
      _confidence = 'SURE';
      _frozenElapsed = Duration.zero;
    });
    if (widget.questionIds.isEmpty) return;
    final targetId = widget.questionIds[_index];
    if (forceFresh) {
      _savedAttempts.remove(targetId);
    }
    try {
      final q = await ref
          .read(bridgeProvider)
          .getQuestionDetail(questionId: targetId);
      if (!mounted || seq != _loadSeq) return;
      _cacheQuestionAst(q);
      final saved = _savedAttempts[q.id];
      if (saved != null) {
        _natCtrl.text = saved.natText;
        setState(() {
          _q = q;
          _mcqSelected = saved.mcqSelected;
          _msqMask = saved.msqMask;
          _confidence = saved.confidence;
          _frozenElapsed = saved.elapsed;
          _verdict = saved.verdict;
          _taggedError = saved.taggedError;
          _showSolution = saved.showSolution;
        });
        return;
      }
      setState(() {
        _q = q;
        _showSolution = _isReadOnly(q);
      });
      if (!_isReadOnly(q)) {
        _startTimer();
      }
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() => _error = '$e');
    }
  }

  void _cueTap() => FeedbackCue.tap(
    service: ref.read(platformServicesProvider).feedback,
    haptics: ref.read(hapticsEnabledProvider),
    sound: ref.read(soundEnabledProvider),
  );

  void _cueSuccess() => FeedbackCue.success(
    service: ref.read(platformServicesProvider).feedback,
    haptics: ref.read(hapticsEnabledProvider),
    sound: ref.read(soundEnabledProvider),
  );

  String _optionLabel(rust_api.QuestionDetailDto q, int i) {
    final labels = _optionLabels;
    if (labels != null && i < labels.length) return labels[i];
    return 'Option ${String.fromCharCode(65 + i)}';
  }

  bool _canSubmit(rust_api.QuestionDetailDto q) {
    if (_isReadOnly(q)) return false;
    return switch (q.qType) {
      'MCQ' => _mcqSelected != null,
      'MSQ' => _msqMask != 0,
      'NAT' => _parseNat() != null,
      _ => false,
    };
  }

  double? _parseNat() {
    final raw = _natCtrl.text.trim();
    if (raw.isEmpty) return null;
    final v = double.tryParse(raw);
    if (v == null || !v.isFinite) return null;
    return v;
  }

  String? _buildResponseJson(String qType) {
    return switch (qType) {
      'MCQ' =>
        _mcqSelected == null
            ? null
            : jsonEncode({'mode': 'mcq', 'idx': _mcqSelected}),
      'MSQ' =>
        _msqMask == 0 ? null : jsonEncode({'mode': 'msq', 'mask': _msqMask}),
      'NAT' => () {
        final v = _parseNat();
        return v == null ? null : jsonEncode({'mode': 'nat', 'value': v});
      }(),
      _ => null,
    };
  }

  Future<String> _ensureSessionId() async {
    final existing = _activeSessionId;
    if (existing != null) return existing;
    final mode = ref.read(sprintSessionModeProvider) ?? 'DAILY_SPRINT';
    final sid = await ref.read(bridgeProvider).startSprintSession(mode: mode);
    _activeSessionId = sid;
    _sessionFinished = false;
    return sid;
  }

  Future<void> _finalizeSessionIfActive() async {
    final sid = _activeSessionId;
    if (sid == null || _sessionFinished || _savedAttempts.isEmpty) return;
    _sessionFinished = true;
    try {
      await ref.read(bridgeProvider).finishSprintSession(sessionId: sid);
      if (mounted && ref.read(activeSprintSessionIdProvider) == sid) {
        ref.read(activeSprintSessionIdProvider.notifier).set(null);
      }
      ref.invalidate(sprintHistoryProvider);
    } catch (e) {
      _sessionFinished = false;
      if (kDebugMode) {
        debugPrint('Failed to finish sprint session $sid: $e');
      }
    }
  }

  Future<void> _submit({bool skip = false, String? confidence}) async {
    final q = _q;
    if (q == null || _isReadOnly(q) || _verdict != null || _submitting) return;
    final responseJson = skip
        ? jsonEncode({'mode': 'skipped'})
        : _buildResponseJson(q.qType);
    if (responseJson == null) {
      setState(() => _error = 'Enter or select an answer, or tap Skip.');
      return;
    }
    _stopTimer();
    final elapsed = _watch.elapsed;
    setState(() {
      _submitting = true;
      _error = null;
    });
    final seq = _loadSeq;
    try {
      final sessionId = await _ensureSessionId();
      final verdict = await ref
          .read(bridgeProvider)
          .submitAttempt(
            sessionId: sessionId,
            itemId: q.id,
            responseJson: responseJson,
            confidenceStr: confidence ?? _confidence,
            elapsedMs: BigInt.from(elapsed.inMilliseconds),
          );
      if (!mounted || seq != _loadSeq) return;
      if (_activeSessionId == sessionId) {
        ref.read(activeSprintSessionIdProvider.notifier).set(sessionId);
      }
      _savedAttempts[q.id] = _SavedAttempt(
        mcqSelected: _mcqSelected,
        msqMask: _msqMask,
        natText: _natCtrl.text,
        itemId: q.id,
        confidence: confidence ?? _confidence,
        qType: q.qType,
        marks: q.marks,
        topicTitle:
            ref.read(topicTitlesProvider).value?[q.topicId] ?? q.topicId,
        elapsed: elapsed,
        verdict: verdict,
        taggedError: null,
        showSolution: false,
      );
      setState(() {
        _verdict = verdict;
        _frozenElapsed = elapsed;
        _submitting = false;
      });
      _cueSuccess();
      // Keep Today, Progress, and Mistakes fresh inside IndexedStack.
      ref.invalidate(diagnosticsProvider);
      ref.invalidate(dailyPlanProvider);
      ref.invalidate(mistakesProvider);
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _error = '$e';
        _submitting = false;
      });
      _resumeTimer();
    }
  }

  Future<void> _tagErrorForAttempt(
    String itemId,
    String attemptId,
    String tag,
  ) async {
    await ref
        .read(bridgeProvider)
        .tagAttemptError(attemptId: attemptId, errorTag: tag);
    final prev = _savedAttempts[itemId];
    if (prev != null) {
      _savedAttempts[itemId] = prev.copyWith(taggedError: tag);
    }
    if (mounted && _q?.id == itemId) {
      setState(() {
        _taggedError = tag;
        _error = null;
      });
    }
    ref.invalidate(diagnosticsProvider);
    ref.invalidate(mistakesProvider);
  }

  Future<void> _tagError(String tag) async {
    final verdict = _verdict;
    final q = _q;
    if (verdict == null || q == null) return;
    try {
      await _tagErrorForAttempt(q.id, verdict.attemptId, tag);
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = 'Failed to tag error: $e');
    }
  }

  void _toggleSolution() {
    final next = !_showSolution;
    final q = _q;
    if (q != null) {
      final prev = _savedAttempts[q.id];
      if (prev != null) {
        _savedAttempts[q.id] = prev.copyWith(showSolution: next);
      }
    }
    setState(() => _showSolution = next);
  }

  void _next() {
    if (_index + 1 < widget.questionIds.length) {
      _index++;
      _loadCurrent();
    }
  }

  void _retryCurrent() {
    _loadCurrent(forceFresh: true);
  }

  void _selectOption(rust_api.QuestionDetailDto q, int idx) {
    if (_submitting) return;
    setState(() {
      if (q.qType == 'MCQ') {
        _mcqSelected = idx;
      } else {
        _msqMask ^= (1 << idx);
      }
      _error = null;
    });
    _cueTap();
  }

  Widget _buildNatInput(BuildContext ctx) {
    final cs = Theme.of(ctx).colorScheme;
    final tt = Theme.of(ctx).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Enter numeric value', style: tt.labelMedium),
        const SizedBox(height: GraterTokens.sm),
        ValueListenableBuilder<TextEditingValue>(
          valueListenable: _natCtrl,
          builder: (_, value, _) => SizedBox(
            height: 44,
            child: TextField(
              controller: _natCtrl,
              enabled: !_submitting,
              onChanged: (_) => setState(() => _error = null),
              keyboardType: const TextInputType.numberWithOptions(
                decimal: true,
                signed: true,
              ),
              style: GraterTokens.mono(size: 15).copyWith(color: cs.onSurface),
              decoration: InputDecoration(
                filled: true,
                fillColor: cs.surfaceContainerLowest,
                hintText: 'e.g. 10 or 10.5',
                hintStyle: GraterTokens.mono(
                  size: 15,
                ).copyWith(color: cs.outline),
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.md,
                  vertical: GraterTokens.sm,
                ),
                border: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.outline),
                ),
                enabledBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.outline),
                ),
                focusedBorder: OutlineInputBorder(
                  borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                  borderSide: BorderSide(color: cs.primary, width: 2),
                ),
                suffixIcon: value.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: 'Clear numeric input',
                        icon: PhosphorIcon(PhosphorIconsRegular.x, size: 16),
                        onPressed: _submitting
                            ? null
                            : () {
                                _natCtrl.clear();
                                setState(() => _error = null);
                              },
                      ),
              ),
            ),
          ),
        ),
        const SizedBox(height: GraterTokens.xs),
        Text(
          'Integer or decimal up to 2 places. No units needed.',
          style: tt.bodySmall,
        ),
      ],
    );
  }

  Widget _buildFullTextOptions(BuildContext ctx, rust_api.QuestionDetailDto q) {
    final cs = Theme.of(ctx).colorScheme;
    final tt = Theme.of(ctx).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(height: GraterTokens.sm),
          Builder(
            builder: (_) {
              final selected =
                  (q.qType == 'MCQ' && _mcqSelected == i) ||
                  (q.qType == 'MSQ' && ((_msqMask >> i) & 1) == 1);
              return GraterCard(
                onTap: _submitting ? null : () => _selectOption(q, i),
                padding: const EdgeInsets.all(GraterTokens.md),
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                surfaceColor: selected
                    ? cs.secondaryContainer
                    : cs.surfaceContainerLow,
                border: Border.all(
                  color: selected ? cs.primary : cs.outlineVariant,
                  width: selected ? 2 : 1,
                ),
                child: Row(
                  children: [
                    Text(
                      String.fromCharCode(65 + i),
                      style: GraterTokens.mono(size: 14).copyWith(
                        color: selected
                            ? cs.onSecondaryContainer
                            : cs.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(width: GraterTokens.md),
                    Expanded(
                      child: Text(
                        _optionLabel(q, i),
                        style: tt.bodyMedium?.copyWith(
                          color: selected
                              ? cs.onSecondaryContainer
                              : cs.onSurface,
                        ),
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        ],
      ],
    );
  }

  Widget _buildDockedLetterBar(BuildContext ctx, rust_api.QuestionDetailDto q) {
    final cs = Theme.of(ctx).colorScheme;
    final tt = Theme.of(ctx).textTheme;
    return Row(
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final letter = String.fromCharCode(65 + i);
                final selected =
                    (q.qType == 'MCQ' && _mcqSelected == i) ||
                    (q.qType == 'MSQ' && ((_msqMask >> i) & 1) == 1);
                return Semantics(
                  button: true,
                  selected: selected,
                  label: 'Option $letter',
                  child: SizedBox(
                    height: 44,
                    child: GraterCard(
                      onTap: _submitting ? null : () => _selectOption(q, i),
                      padding: EdgeInsets.zero,
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusMd,
                      ),
                      surfaceColor: selected
                          ? cs.secondaryContainer
                          : cs.surface,
                      border: Border.all(
                        color: selected ? cs.primary : cs.outlineVariant,
                      ),
                      child: Center(
                        child: Text(
                          letter,
                          style: tt.titleMedium?.copyWith(
                            color: selected
                                ? cs.onSecondaryContainer
                                : cs.onSurface,
                          ),
                        ),
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ],
    );
  }

  Widget _buildConfidenceSubmitRow(
    BuildContext ctx,
    rust_api.QuestionDetailDto q,
  ) {
    final cs = Theme.of(ctx).colorScheme;
    final options = q.qType == 'NAT'
        ? const [('GUESS', 'Guess'), ('SURE', 'Sure')]
        : const [('GUESS', 'Guess'), ('FIFTY', '50-50'), ('SURE', 'Sure')];

    return Row(
      children: [
        for (var i = 0; i < options.length; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final (code, label) = options[i];
                final (bg, fg, border) = switch (code) {
                  'GUESS' => (
                    cs.surfaceContainerHigh,
                    cs.onSurface,
                    BorderSide(color: cs.outlineVariant),
                  ),
                  'FIFTY' => (
                    cs.secondaryContainer,
                    cs.onSecondaryContainer,
                    BorderSide.none,
                  ),
                  _ => (cs.primary, cs.onPrimary, BorderSide.none),
                };
                return FilledButton(
                  onPressed: _submitting
                      ? null
                      : () {
                          _cueTap();
                          _submit(confidence: code);
                        },
                  style: FilledButton.styleFrom(
                    backgroundColor: bg,
                    foregroundColor: fg,
                    side: border,
                    shape: const StadiumBorder(),
                    padding: const EdgeInsets.symmetric(
                      horizontal: GraterTokens.md,
                      vertical: GraterTokens.sm,
                    ),
                    minimumSize: const Size.fromHeight(44),
                  ),
                  child: Text(label),
                );
              },
            ),
          ),
        ],
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final bridge = ref.watch(bridgeProvider);
    final assetCache = ref.watch(astAssetCacheProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;

    if (widget.questionIds.isEmpty) {
      return Scaffold(
        appBar: AppBar(
          title: const Text('Sprint'),
          actions: [
            Padding(
              padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
              child: Center(
                child: Text(
                  '0 / 0',
                  style: GraterTokens.captionMono.copyWith(
                    color: cs.onSurfaceVariant,
                  ),
                ),
              ),
            ),
          ],
        ),
        body: Center(
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(GraterTokens.pageMargin),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 420),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Container(
                    width: 56,
                    height: 56,
                    decoration: BoxDecoration(
                      color: cs.surfaceContainerHigh,
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusLg,
                      ),
                    ),
                    alignment: Alignment.center,
                    child: PhosphorIcon(
                      PhosphorIconsRegular.lightning,
                      size: 26,
                      color: cs.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(height: GraterTokens.lg),
                  Text(
                    'No active sprint queue',
                    style: tt.headlineLarge,
                    textAlign: TextAlign.center,
                  ),
                  const SizedBox(height: GraterTokens.sm),
                  Text(
                    'Start a Daily Sprint from Today or drill a topic from Progress.',
                    style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
                    textAlign: TextAlign.center,
                  ),
                  const SizedBox(height: GraterTokens.lg),
                  SizedBox(
                    width: double.infinity,
                    child: FilledButton.icon(
                      onPressed: () =>
                          ref.read(tabIndexProvider.notifier).set(0),
                      icon: PhosphorIcon(
                        PhosphorIconsRegular.calendarCheck,
                        size: 18,
                      ),
                      label: const Text('Go to Today'),
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      );
    }

    final q = _q;
    final readOnly = q != null && _isReadOnly(q);
    final elapsed = _displayElapsed;
    final overTime =
        q != null &&
        !readOnly &&
        _verdict == null &&
        elapsed.inSeconds > q.expectedSecs;
    final savedCount = _savedAttempts.length;
    final progressValue = (_index + 1) / widget.questionIds.length;
    final isLast = _index + 1 >= widget.questionIds.length;

    return Scaffold(
      appBar: AppBar(
        shape: const Border(),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: 'Exit sprint',
          icon: PhosphorIcon(PhosphorIconsRegular.x, size: 20),
          onPressed: () => _showExitDialog(context, savedCount),
        ),
        actions: [
          if (ref.watch(showStopwatchProvider))
            Padding(
              padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  PhosphorIcon(
                    PhosphorIconsRegular.clock,
                    size: 16,
                    color: overTime ? cs.error : cs.primary,
                  ),
                  const SizedBox(width: GraterTokens.xs),
                  Text(
                    formatClock(elapsed),
                    style: GraterTokens.captionMono.copyWith(
                      color: overTime ? cs.error : cs.onSurfaceVariant,
                    ),
                  ),
                ],
              ),
            ),
        ],
      ),
      body: Column(
        children: [
          LinearProgressIndicator(
            value: progressValue,
            minHeight: 4,
            backgroundColor: cs.surfaceContainerHighest,
            color: cs.primary,
          ),
          Expanded(
            child: q == null
                ? Center(
                    child: _error == null
                        ? const CircularProgressIndicator()
                        : Text('Error: $_error'),
                  )
                : ListView(
                    padding: const EdgeInsets.all(GraterTokens.pageMargin),
                    children: [
                      Center(
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(
                            maxWidth: GraterTokens.sprintMaxWidth,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              // Metadata row 1: Topic · qType · marks + source badge
                              Row(
                                children: [
                                  Expanded(
                                    child: Text(
                                      '${titles[q.topicId] ?? q.topicId} · ${q.qType}'
                                      '${q.marks != null ? ' · ${q.marks}m' : ''}',
                                      style: tt.titleSmall,
                                    ),
                                  ),
                                  const SizedBox(width: GraterTokens.sm),
                                  StatusBadge(
                                    label: answerSourceLabel(q.answerSource),
                                  ),
                                ],
                              ),
                              const SizedBox(height: GraterTokens.xs),
                              // Metadata row 2: source label + tappable N/M jump pill
                              Row(
                                children: [
                                  Expanded(
                                    child: Text(
                                      [
                                        q.sourceLabel,
                                        if (qTypeLabel(q.qType).isNotEmpty)
                                          qTypeLabel(q.qType),
                                        if (q.negMarks < 0)
                                          '${q.negMarks.toStringAsFixed(2)} neg',
                                      ].join(' · '),
                                      style: tt.bodySmall,
                                    ),
                                  ),
                                  const SizedBox(width: GraterTokens.sm),
                                  Material(
                                    color: cs.surfaceContainer,
                                    borderRadius: BorderRadius.circular(9999),
                                    child: InkWell(
                                      onTap: () =>
                                          _showQuestionJumpSheet(context),
                                      borderRadius: BorderRadius.circular(9999),
                                      child: Container(
                                        padding: const EdgeInsets.symmetric(
                                          horizontal: GraterTokens.sm,
                                          vertical: GraterTokens.xs,
                                        ),
                                        decoration: BoxDecoration(
                                          borderRadius: BorderRadius.circular(
                                            9999,
                                          ),
                                          border: Border.all(
                                            color: cs.outlineVariant,
                                          ),
                                        ),
                                        child: Row(
                                          mainAxisSize: MainAxisSize.min,
                                          children: [
                                            Text(
                                              '${_index + 1} / ${widget.questionIds.length}',
                                              style: GraterTokens.captionMono
                                                  .copyWith(
                                                    color: cs.onSurface,
                                                  ),
                                            ),
                                            const SizedBox(
                                              width: GraterTokens.xs,
                                            ),
                                            PhosphorIcon(
                                              PhosphorIconsRegular.caretDown,
                                              size: 13,
                                              color: cs.onSurfaceVariant,
                                            ),
                                          ],
                                        ),
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                              if (readOnly) ...[
                                const SizedBox(height: GraterTokens.md),
                                ReadOnlyNoticeBanner(
                                  deprecated2027: q.deprecated2027,
                                ),
                              ],
                              const SizedBox(height: GraterTokens.lg),
                              QuestionPromptSection(
                                promptAst: q.promptAst,
                                promptImages: _promptImages,
                                promptText: _promptText,
                                assetLoader: (id) =>
                                    bridge.getAssetBytes(assetId: id),
                                assetCache: assetCache,
                              ),
                              if (_verdict == null && !readOnly) ...[
                                if (q.qType == 'NAT') ...[
                                  const SizedBox(height: GraterTokens.lg),
                                  _buildNatInput(context),
                                ] else if (_hasOptionText(q)) ...[
                                  const SizedBox(height: GraterTokens.lg),
                                  _buildFullTextOptions(context, q),
                                ],
                              ],
                              if (_verdict != null) ...[
                                const SizedBox(height: GraterTokens.lg),
                                _buildVerdictCard(
                                  context,
                                  q: q,
                                  verdict: _verdict!,
                                  titles: titles,
                                  bridge: bridge,
                                  assetCache: assetCache,
                                ),
                              ],
                              if (_verdict != null || readOnly) ...[
                                const SizedBox(height: GraterTokens.md),
                                SolutionCard(
                                  solutionAst: q.solutionAst,
                                  predecodedBlocks: _solutionBlocks,
                                  expanded: _showSolution,
                                  onToggle: _toggleSolution,
                                  assetLoader: (id) =>
                                      bridge.getAssetBytes(assetId: id),
                                  assetCache: assetCache,
                                ),
                              ],
                              if (_error != null)
                                Padding(
                                  padding: const EdgeInsets.only(
                                    top: GraterTokens.md,
                                  ),
                                  child: Text(
                                    'Error: $_error',
                                    style: tt.bodyMedium?.copyWith(
                                      color: cs.error,
                                    ),
                                  ),
                                ),
                              const SizedBox(height: GraterTokens.lg),
                            ],
                          ),
                        ),
                      ),
                    ],
                  ),
          ),
        ],
      ),
      bottomNavigationBar: q == null
          ? null
          : GraterBottomActionBar(
              maxWidth: GraterTokens.sprintMaxWidth,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  if (_verdict == null &&
                      !readOnly &&
                      q.qType != 'NAT' &&
                      !_hasOptionText(q)) ...[
                    _buildDockedLetterBar(context, q),
                    const SizedBox(height: GraterTokens.sm),
                  ],
                  if (_verdict == null && !readOnly)
                    _canSubmit(q)
                        ? _buildConfidenceSubmitRow(context, q)
                        : SizedBox(
                            width: double.infinity,
                            child: OutlinedButton(
                              onPressed: _submitting
                                  ? null
                                  : () => _submit(skip: true),
                              style: OutlinedButton.styleFrom(
                                minimumSize: const Size.fromHeight(44),
                              ),
                              child: const Text('Skip'),
                            ),
                          )
                  else
                    SizedBox(
                      width: double.infinity,
                      child: FilledButton(
                        onPressed: isLast
                            ? () => _finishSprint(context)
                            : _next,
                        style: FilledButton.styleFrom(
                          minimumSize: const Size.fromHeight(44),
                        ),
                        child: Text(isLast ? 'Finish sprint' : 'Next'),
                      ),
                    ),
                ],
              ),
            ),
    );
  }

  Widget _buildVerdictCard(
    BuildContext context, {
    required rust_api.QuestionDetailDto q,
    required rust_api.AttemptVerdictDto verdict,
    required Map<String, String> titles,
    required GraterBridge bridge,
    required AstAssetCache assetCache,
  }) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;

    final (bg, fg, borderCol, icon) = verdict.isSkipped
        ? (
            GraterTokens.warningContainer(dark),
            GraterTokens.onWarningContainer(dark),
            GraterTokens.warning(dark),
            PhosphorIconsFill.skipForward,
          )
        : verdict.isCorrect
        ? (
            GraterTokens.successContainer(dark),
            GraterTokens.onSuccessContainer(dark),
            GraterTokens.success(dark),
            PhosphorIconsFill.checkCircle,
          )
        : (
            cs.errorContainer,
            cs.onErrorContainer,
            cs.error,
            PhosphorIconsFill.xCircle,
          );

    final headline = verdict.isSkipped
        ? 'Skipped (0.00)'
        : verdict.isCorrect
        ? 'Correct (${formatSignedMarks(verdict.scoreDelta)}) · next in ${verdict.nextIntervalDays.toStringAsFixed(1)}d'
        : 'Incorrect (${formatSignedMarks(verdict.scoreDelta)})';

    final intervalPart = verdict.falseMastery
        ? 'FSRS reset to ${verdict.nextIntervalDays.toStringAsFixed(1)}d'
        : 'next in ${verdict.nextIntervalDays.toStringAsFixed(1)}d';

    final subtitleParts = [
      'Answered in ${_frozenElapsed.inSeconds}s',
      if (!verdict.isCorrect) 'Answer: ${verdict.correctAnswerDisplay}',
      if (!verdict.isCorrect) intervalPart,
    ];

    return GraterCard(
      surfaceColor: bg,
      borderRadius: BorderRadius.circular(GraterTokens.radius),
      border: Border.all(color: borderCol),
      padding: const EdgeInsets.all(GraterTokens.lg),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(
            children: [
              PhosphorIcon(icon, size: 22, color: fg),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: Text(
                  headline,
                  style: tt.titleMedium?.copyWith(
                    color: fg,
                    fontFeatures: const [FontFeature.tabularFigures()],
                  ),
                ),
              ),
              if (verdict.falseMastery) ...[
                const SizedBox(width: GraterTokens.sm),
                StatusBadge(
                  label: 'FALSE MASTERY',
                  background: GraterTokens.warningContainer(dark),
                  foreground: GraterTokens.onWarningContainer(dark),
                  border: Border.all(
                    color: GraterTokens.warning(dark).withValues(alpha: 0.4),
                  ),
                ),
              ],
            ],
          ),
          const SizedBox(height: GraterTokens.xs),
          Text(
            subtitleParts.join(' · '),
            style: tt.bodySmall?.copyWith(
              color: fg.withValues(alpha: 0.9),
              fontFeatures: const [FontFeature.tabularFigures()],
            ),
          ),
          const SizedBox(height: GraterTokens.sm),
          Wrap(
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.xs,
            children: [
              TextButton.icon(
                style: TextButton.styleFrom(foregroundColor: fg),
                onPressed: () {
                  final saved = _savedAttempts[q.id];
                  final userLabel = _formatUserSelection(
                    qType: q.qType,
                    isSkipped: verdict.isSkipped,
                    mcqSelected: saved?.mcqSelected ?? _mcqSelected,
                    msqMask: saved?.msqMask ?? _msqMask,
                    natText: saved?.natText ?? _natCtrl.text,
                  );
                  Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => AnswerReviewScreen(
                        question: q,
                        verdict: verdict,
                        confidence: saved?.confidence ?? _confidence,
                        userSelectionLabel: userLabel,
                        elapsedMs: _frozenElapsed.inMilliseconds,
                        taggedError: saved?.taggedError ?? _taggedError,
                        index: _index,
                        total: widget.questionIds.length,
                        topicTitle: titles[q.topicId] ?? q.topicId,
                        assetLoader: (id) => bridge.getAssetBytes(assetId: id),
                        assetCache: assetCache,
                        onTag: _tagError,
                        onNext: _index + 1 < widget.questionIds.length
                            ? () {
                                Navigator.pop(context);
                                _next();
                              }
                            : null,
                      ),
                    ),
                  );
                },
                icon: PhosphorIcon(PhosphorIconsRegular.notePencil, size: 16),
                label: const Text('Review'),
              ),
              TextButton.icon(
                style: TextButton.styleFrom(foregroundColor: fg),
                onPressed: _retryCurrent,
                icon: PhosphorIcon(
                  PhosphorIconsRegular.arrowClockwise,
                  size: 16,
                ),
                label: const Text('Retry'),
              ),
            ],
          ),
          if (!verdict.isCorrect) ...[
            const SizedBox(height: GraterTokens.sm),
            Text(
              verdict.isSkipped
                  ? 'Why did you skip?'
                  : 'Tag root cause (1-tap)',
              style: tt.labelSmall?.copyWith(color: fg),
            ),
            const SizedBox(height: GraterTokens.xs),
            Wrap(
              spacing: GraterTokens.xs,
              runSpacing: GraterTokens.xs,
              children: [
                for (final (code, label) in kErrorTags)
                  ChoiceChip(
                    label: Text(label),
                    selected: _taggedError == code,
                    backgroundColor: cs.surfaceContainerLowest,
                    selectedColor: cs.primary,
                    labelStyle: tt.labelMedium?.copyWith(
                      color: _taggedError == code ? cs.onPrimary : cs.onSurface,
                    ),
                    side: BorderSide(
                      color: _taggedError == code
                          ? cs.primary
                          : cs.outlineVariant,
                    ),
                    onSelected: (_) => _tagError(code),
                  ),
              ],
            ),
          ],
        ],
      ),
    );
  }

  Future<void> _showQuestionJumpSheet(BuildContext context) async {
    await showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      backgroundColor: Theme.of(context).colorScheme.surfaceContainerLow,
      builder: (ctx) {
        final cs = Theme.of(ctx).colorScheme;
        final tt = Theme.of(ctx).textTheme;
        final dark = Theme.of(ctx).brightness == Brightness.dark;
        return SafeArea(
          child: Padding(
            padding: const EdgeInsets.fromLTRB(
              GraterTokens.pageMargin,
              0,
              GraterTokens.pageMargin,
              GraterTokens.xl,
            ),
            child: ConstrainedBox(
              constraints: const BoxConstraints(
                maxWidth: GraterTokens.sprintMaxWidth,
              ),
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Sprint questions', style: tt.titleMedium),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    'Jump to any question in this sprint',
                    style: tt.bodySmall,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  LayoutBuilder(
                    builder: (_, box) {
                      const gap = GraterTokens.sm;
                      final cellWidth = (box.maxWidth - gap * 3) / 4;
                      return Wrap(
                        spacing: gap,
                        runSpacing: gap,
                        children: [
                          for (var i = 0; i < widget.questionIds.length; i++)
                            SizedBox(
                              width: cellWidth,
                              child: _jumpCell(ctx, i, cs, dark),
                            ),
                        ],
                      );
                    },
                  ),
                  const SizedBox(height: GraterTokens.md),
                  const Divider(height: 1),
                  const SizedBox(height: GraterTokens.sm),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.spaceBetween,
                    children: [
                      _legendDot(ctx, GraterTokens.success(dark), 'Done'),
                      _legendDot(ctx, GraterTokens.warning(dark), 'Skipped'),
                      _legendDot(ctx, cs.primary, 'Current'),
                      _legendDot(ctx, cs.outlineVariant, 'Upcoming'),
                    ],
                  ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }

  Widget _legendDot(BuildContext ctx, Color color, String label) => Row(
    mainAxisSize: MainAxisSize.min,
    children: [
      Container(
        width: 10,
        height: 10,
        decoration: BoxDecoration(color: color, shape: BoxShape.circle),
      ),
      const SizedBox(width: GraterTokens.xs),
      Text(
        label,
        style: Theme.of(ctx).textTheme.labelSmall?.copyWith(
          color: Theme.of(ctx).colorScheme.onSurfaceVariant,
        ),
      ),
    ],
  );

  Widget _jumpCell(BuildContext ctx, int i, ColorScheme cs, bool dark) {
    final targetId = widget.questionIds[i];
    final saved = _savedAttempts[targetId];
    final isCurrent = i == _index;
    Color bg = cs.surfaceContainer;
    Color fg = cs.onSurfaceVariant;
    IconData? icon;
    if (isCurrent) {
      bg = cs.primary;
      fg = cs.onPrimary;
    } else if (saved != null) {
      if (saved.verdict.isSkipped) {
        bg = GraterTokens.warningContainer(dark);
        fg = GraterTokens.onWarningContainer(dark);
        icon = PhosphorIconsFill.skipForward;
      } else if (saved.verdict.isCorrect) {
        bg = GraterTokens.successContainer(dark);
        fg = GraterTokens.onSuccessContainer(dark);
        icon = PhosphorIconsFill.checkCircle;
      } else {
        bg = cs.errorContainer;
        fg = cs.onErrorContainer;
        icon = PhosphorIconsFill.xCircle;
      }
    }
    return Material(
      color: bg,
      borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
      child: InkWell(
        onTap: () {
          Navigator.pop(ctx);
          setState(() => _index = i);
          _loadCurrent();
        },
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        child: SizedBox(
          height: 44,
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Text(
                '${i + 1}',
                style: GraterTokens.mono(size: 14).copyWith(color: fg),
              ),
              if (icon != null) ...[
                const SizedBox(width: GraterTokens.xs),
                PhosphorIcon(icon, size: 14, color: fg),
              ],
            ],
          ),
        ),
      ),
    );
  }

  Future<void> _showExitDialog(BuildContext context, int savedCount) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Pause and exit sprint?'),
        content: Text(
          '$savedCount of ${widget.questionIds.length} questions are saved. '
          'Your FSRS updates are recorded, and you can resume the remaining '
          '${widget.questionIds.length - savedCount} from Today.',
        ),
        actions: [
          Row(
            children: [
              Expanded(
                child: FilledButton(
                  onPressed: () => Navigator.pop(ctx, false),
                  child: const Text('Keep going'),
                ),
              ),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: OutlinedButton(
                  onPressed: () => Navigator.pop(ctx, true),
                  child: const Text('Exit sprint'),
                ),
              ),
            ],
          ),
        ],
      ),
    );
    if (confirmed == true && context.mounted) {
      _stopTimer();
      await _finalizeSessionIfActive();
      if (!context.mounted) return;
      ref
          .read(tabIndexProvider.notifier)
          .set(ref.read(sprintOriginTabProvider));
    }
  }

  Future<void> _finishSprint(BuildContext context) async {
    await _finalizeSessionIfActive();
    if (!context.mounted) return;
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final targetRetention =
        ref.read(dailyPlanProvider).value?.targetRetention ?? 0.90;
    final savedList = [
      for (final id in widget.questionIds)
        if (_savedAttempts.containsKey(id)) _savedAttempts[id]!,
    ];
    final verdicts = [for (final a in savedList) a.verdict];
    final reviews = [
      for (final a in savedList)
        SprintReview(
          topicTitle: a.topicTitle,
          qType: a.qType,
          confidence: a.confidence,
          marks: a.marks,
          verdict: a.verdict,
        ),
    ];
    final elapsed = _savedAttempts.values.fold<int>(
      0,
      (sum, a) => sum + a.elapsed.inMilliseconds,
    );
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      backgroundColor: cs.surface,
      builder: (ctx) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.85,
        maxChildSize: 0.95,
        builder: (_, controller) => SprintSummarySheet(
          verdicts: verdicts,
          reviews: reviews,
          elapsedMs: elapsed,
          targetRetention: targetRetention,
          scrollController: controller,
          onReviewAnswers: savedList.isEmpty
              ? null
              : () {
                  final startIdx = savedList.indexWhere(
                    (a) => !a.verdict.isCorrect && !a.verdict.isSkipped,
                  );
                  Navigator.pop(ctx);
                  if (!context.mounted) return;
                  Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => _SavedAttemptsReviewRoute(
                        attempts: savedList,
                        initialIndex: startIdx < 0 ? 0 : startIdx,
                        questionIds: widget.questionIds,
                        bridge: ref.read(bridgeProvider),
                        assetCache: ref.read(astAssetCacheProvider),
                        onTag: _tagErrorForAttempt,
                      ),
                    ),
                  );
                },
          onClose: () {
            Navigator.pop(ctx);
            ref
                .read(tabIndexProvider.notifier)
                .set(ref.read(sprintOriginTabProvider));
          },
          onViewProgress: () {
            Navigator.pop(ctx);
            ref.read(tabIndexProvider.notifier).set(3);
          },
          cs: cs,
          tt: tt,
        ),
      ),
    );
  }
}

class _SavedAttemptsReviewRoute extends StatefulWidget {
  final List<_SavedAttempt> attempts;
  final int initialIndex;
  final List<String> questionIds;
  final GraterBridge bridge;
  final AstAssetCache assetCache;
  final Future<void> Function(String itemId, String attemptId, String tag)
  onTag;

  const _SavedAttemptsReviewRoute({
    required this.attempts,
    required this.initialIndex,
    required this.questionIds,
    required this.bridge,
    required this.assetCache,
    required this.onTag,
  });

  @override
  State<_SavedAttemptsReviewRoute> createState() =>
      _SavedAttemptsReviewRouteState();
}

class _SavedAttemptsReviewRouteState extends State<_SavedAttemptsReviewRoute> {
  late int _pos = widget.initialIndex;
  late final List<_SavedAttempt> _attempts = List.of(widget.attempts);
  final Map<String, rust_api.QuestionDetailDto> _details = {};
  String? _error;

  @override
  void initState() {
    super.initState();
    _loadCurrent();
  }

  Future<void> _loadCurrent() async {
    final attempt = _attempts[_pos];
    if (_details.containsKey(attempt.itemId)) return;
    setState(() => _error = null);
    try {
      final q = await widget.bridge.getQuestionDetail(
        questionId: attempt.itemId,
      );
      if (!mounted) return;
      setState(() => _details[attempt.itemId] = q);
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = 'Failed to load question: $e');
    }
  }

  @override
  Widget build(BuildContext context) {
    final attempt = _attempts[_pos];
    final q = _details[attempt.itemId];
    if (q == null) {
      return Scaffold(
        appBar: AppBar(title: const Text('Answer Review')),
        body: Center(
          child: _error != null
              ? Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text(_error!),
                    const SizedBox(height: GraterTokens.md),
                    FilledButton(
                      onPressed: _loadCurrent,
                      child: const Text('Retry'),
                    ),
                  ],
                )
              : const CircularProgressIndicator(),
        ),
      );
    }
    final queueIdx = widget.questionIds.indexOf(attempt.itemId);
    final userLabel = _formatUserSelection(
      qType: attempt.qType,
      isSkipped: attempt.verdict.isSkipped,
      mcqSelected: attempt.mcqSelected,
      msqMask: attempt.msqMask,
      natText: attempt.natText,
    );
    return AnswerReviewScreen(
      question: q,
      verdict: attempt.verdict,
      confidence: attempt.confidence,
      userSelectionLabel: userLabel,
      taggedError: attempt.taggedError,
      elapsedMs: attempt.elapsed.inMilliseconds,
      index: queueIdx < 0 ? _pos : queueIdx,
      total: widget.questionIds.length,
      topicTitle: attempt.topicTitle,
      assetLoader: (id) => widget.bridge.getAssetBytes(assetId: id),
      assetCache: widget.assetCache,
      onTag: (tag) async {
        await widget.onTag(attempt.itemId, attempt.verdict.attemptId, tag);
        if (!mounted) return;
        setState(() {
          _attempts[_pos] = _attempts[_pos].copyWith(taggedError: tag);
        });
      },
      onPrevious: _pos > 0
          ? () {
              setState(() => _pos--);
              _loadCurrent();
            }
          : null,
      onNext: _pos + 1 < _attempts.length
          ? () {
              setState(() => _pos++);
              _loadCurrent();
            }
          : null,
    );
  }
}
