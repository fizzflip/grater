import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/question_widgets.dart';
import 'answer_review_screen.dart';
import 'saved_attempts_review_route.dart';
import 'sprint_models.dart';
import 'sprint_summary_screen.dart';
import 'sprint_widgets.dart';

/// Orchestrator for active Sprint sessions: lifecycle, stopwatch, load-sequence
/// guard, submission/tagging, and composition of cohesive sprint widgets.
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
  bool _appResumed = true;
  int? _mcqSelected;
  int _msqMask = 0;
  final TextEditingController _natCtrl = TextEditingController();
  bool _showSolution = false;
  bool _submitting = false;
  rust_api.AttemptVerdictDto? _verdict;
  String? _taggedError;
  String? _error;
  final Map<String, SavedAttempt> _savedAttempts = {};
  List<Map<String, dynamic>>? _promptBlocksFull;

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

  bool _hasOptionText() => _optionLabels != null && _optionLabels!.isNotEmpty;

  void _startTimer() {
    _watch.stop();
    _watch.reset();
    _frozenElapsed = Duration.zero;
    if (widget.isActive && _appResumed) {
      _watch.start();
    }
  }

  void _resumeTimer() {
    final q = _q;
    if (!_watch.isRunning &&
        widget.isActive &&
        _appResumed &&
        q != null &&
        !_isReadOnly(q) &&
        _verdict == null &&
        !_submitting) {
      _watch.start();
    }
  }

  void _stopTimer() {
    _watch.stop();
  }

  void _cacheQuestionAst(rust_api.QuestionDetailDto q) {
    final split = splitPromptAst(q.promptAst);
    _promptBlocksFull = decodeAstBlocks(q.promptAst);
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
      _promptBlocksFull = null;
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

  double? _parseNat() {
    final raw = _natCtrl.text.trim();
    if (raw.isEmpty) return null;
    final v = double.tryParse(raw);
    if (v == null || !v.isFinite) return null;
    return v;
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
    if (existing != null && !_sessionFinished) return existing;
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
    final tracked = ref.read(activeSprintSessionProvider);
    if (tracked != null && tracked.sessionId == sid) {
      await finishActiveSprintSession(ref);
      return;
    }
    try {
      await ref.read(bridgeProvider).finishSprintSession(sessionId: sid);
      ref.invalidate(sprintHistoryProvider);
    } catch (e) {
      _sessionFinished = false;
      if (kDebugMode) {
        debugPrint('Failed to finish sprint session $sid: $e');
      }
    }
  }

  Future<void> _submit({bool skip = false, String confidence = 'SURE'}) async {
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
            confidenceStr: confidence,
            elapsedMs: BigInt.from(elapsed.inMilliseconds),
          );
      if (!mounted || seq != _loadSeq) return;
      _savedAttempts[q.id] = SavedAttempt(
        mcqSelected: _mcqSelected,
        msqMask: _msqMask,
        natText: _natCtrl.text,
        itemId: q.id,
        confidence: confidence,
        qType: q.qType,
        marks: q.marks,
        topicTitle:
            ref.read(topicTitlesProvider).value?[q.topicId] ?? q.topicId,
        elapsed: elapsed,
        verdict: verdict,
        taggedError: null,
        showSolution: false,
      );
      if (_activeSessionId == sessionId && !_sessionFinished) {
        ref
            .read(activeSprintSessionProvider.notifier)
            .set(
              ActiveSprintSession(
                sessionId: sessionId,
                savedCount: _savedAttempts.length,
                totalCount: widget.questionIds.length,
              ),
            );
      }
      setState(() {
        _verdict = verdict;
        _frozenElapsed = elapsed;
        _submitting = false;
      });
      _cueSuccess();
      markOrInvalidateTabs(ref, today: true, analytics: true);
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
    markOrInvalidateTabs(ref, analytics: true);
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

  Future<void> _openExitDialog(BuildContext context) async {
    final confirmed = await showSprintExitDialog(
      context,
      savedCount: _savedAttempts.length,
      totalCount: widget.questionIds.length,
    );
    if (confirmed && context.mounted) {
      _stopTimer();
      await _finalizeSessionIfActive();
      if (!context.mounted) return;
      ref
          .read(tabIndexProvider.notifier)
          .set(ref.read(sprintOriginTabProvider));
    }
  }

  void _openReviewRoute(
    BuildContext context,
    List<SavedAttempt> savedList,
    int initialIndex,
  ) {
    Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (_) => SavedAttemptsReviewRoute(
          attempts: savedList,
          initialIndex: initialIndex,
          questionIds: widget.questionIds,
          bridge: ref.read(bridgeProvider),
          assetCache: ref.read(astAssetCacheProvider),
          onTag: _tagErrorForAttempt,
        ),
      ),
    );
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
                  _openReviewRoute(
                    context,
                    savedList,
                    startIdx < 0 ? 0 : startIdx,
                  );
                },
          onReviewIndex: savedList.isEmpty
              ? null
              : (i) {
                  Navigator.pop(ctx);
                  if (!context.mounted) return;
                  _openReviewRoute(context, savedList, i);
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

  @override
  Widget build(BuildContext context) {
    // Stay synchronized if AppShell Back, window exit, or Reset clears the session.
    ref.listen<ActiveSprintSession?>(activeSprintSessionProvider, (prev, next) {
      if (prev != null && next == null && prev.sessionId == _activeSessionId) {
        _sessionFinished = true;
        _activeSessionId = null;
      }
    });

    if (widget.questionIds.isEmpty) {
      return SprintEmptyQueueView(
        onGoToToday: () => ref.read(tabIndexProvider.notifier).set(0),
      );
    }

    final assetLoader = ref.watch(astAssetLoaderProvider);
    final assetCache = ref.watch(astAssetCacheProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final q = _q;
    final readOnly = q != null && _isReadOnly(q);
    final progressValue = (_index + 1) / widget.questionIds.length;
    final isLast = _index + 1 >= widget.questionIds.length;
    final timerRunning =
        q != null &&
        !readOnly &&
        _verdict == null &&
        !_submitting &&
        widget.isActive &&
        _appResumed;

    return Scaffold(
      appBar: AppBar(
        shape: const Border(),
        automaticallyImplyLeading: false,
        leading: IconButton(
          tooltip: 'Exit sprint',
          icon: PhosphorIcon(PhosphorIconsRegular.x, size: 20),
          onPressed: () => _openExitDialog(context),
        ),
        actions: [
          _SprintStopwatchChip(
            watch: _watch,
            frozenElapsed: _frozenElapsed,
            isFrozen: _verdict != null,
            isRunning: timerRunning,
            expectedSecs: q?.expectedSecs,
            readOnly: readOnly,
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
                                      onTap: () => showSprintJumpSheet(
                                        context,
                                        questionIds: widget.questionIds,
                                        currentIndex: _index,
                                        savedAttempts: _savedAttempts,
                                        onJump: (i) {
                                          setState(() => _index = i);
                                          _loadCurrent();
                                        },
                                      ),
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
                                assetLoader: assetLoader,
                                assetCache: assetCache,
                              ),
                              if (_verdict == null && !readOnly) ...[
                                if (q.qType == 'NAT') ...[
                                  const SizedBox(height: GraterTokens.lg),
                                  SprintNatInput(
                                    controller: _natCtrl,
                                    enabled: !_submitting,
                                    onChanged: () {
                                      if (_error != null) {
                                        setState(() => _error = null);
                                      }
                                    },
                                    onClear: () {
                                      _natCtrl.clear();
                                      if (_error != null) {
                                        setState(() => _error = null);
                                      }
                                    },
                                  ),
                                ] else if (_hasOptionText()) ...[
                                  const SizedBox(height: GraterTokens.lg),
                                  SprintFullTextOptions(
                                    qType: q.qType,
                                    labels: _optionLabels!,
                                    mcqSelected: _mcqSelected,
                                    msqMask: _msqMask,
                                    enabled: !_submitting,
                                    onSelect: (i) => _selectOption(q, i),
                                  ),
                                ],
                              ],
                              if (_verdict != null) ...[
                                const SizedBox(height: GraterTokens.lg),
                                SprintVerdictCard(
                                  verdict: _verdict!,
                                  elapsed: _frozenElapsed,
                                  taggedError: _taggedError,
                                  onReview: () {
                                    final saved = _savedAttempts[q.id];
                                    final userLabel = formatUserSelection(
                                      qType: q.qType,
                                      isSkipped: _verdict!.isSkipped,
                                      mcqSelected:
                                          saved?.mcqSelected ?? _mcqSelected,
                                      msqMask: saved?.msqMask ?? _msqMask,
                                      natText: saved?.natText ?? _natCtrl.text,
                                    );
                                    Navigator.of(context).push<void>(
                                      MaterialPageRoute<void>(
                                        builder: (_) => AnswerReviewScreen(
                                          question: q,
                                          verdict: _verdict!,
                                          confidence:
                                              saved?.confidence ?? 'SURE',
                                          userSelectionLabel: userLabel,
                                          elapsedMs:
                                              _frozenElapsed.inMilliseconds,
                                          taggedError:
                                              saved?.taggedError ??
                                              _taggedError,
                                          index: _index,
                                          total: widget.questionIds.length,
                                          topicTitle:
                                              titles[q.topicId] ?? q.topicId,
                                          predecodedPromptBlocks:
                                              _promptBlocksFull,
                                          predecodedSolutionBlocks:
                                              _solutionBlocks,
                                          assetLoader: assetLoader,
                                          assetCache: assetCache,
                                          onTag: _tagError,
                                          onNext:
                                              _index + 1 <
                                                  widget.questionIds.length
                                              ? () {
                                                  Navigator.pop(context);
                                                  _next();
                                                }
                                              : null,
                                        ),
                                      ),
                                    );
                                  },
                                  onRetry: () => _loadCurrent(forceFresh: true),
                                  onTagError: _tagError,
                                ),
                              ],
                              if (_verdict != null || readOnly) ...[
                                const SizedBox(height: GraterTokens.md),
                                SolutionCard(
                                  solutionAst: q.solutionAst,
                                  predecodedBlocks: _solutionBlocks,
                                  expanded: _showSolution,
                                  onToggle: _toggleSolution,
                                  assetLoader: assetLoader,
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
                      !_hasOptionText()) ...[
                    SprintDockedOptions(
                      qType: q.qType,
                      mcqSelected: _mcqSelected,
                      msqMask: _msqMask,
                      enabled: !_submitting,
                      onSelect: (i) => _selectOption(q, i),
                    ),
                    const SizedBox(height: GraterTokens.sm),
                  ],
                  if (_verdict == null && !readOnly)
                    q.qType == 'NAT'
                        ? ValueListenableBuilder<TextEditingValue>(
                            valueListenable: _natCtrl,
                            builder: (_, _, _) => _canSubmit(q)
                                ? SprintConfidenceSubmitRow(
                                    qType: q.qType,
                                    enabled: !_submitting,
                                    onSubmit: (code) {
                                      _cueTap();
                                      _submit(confidence: code);
                                    },
                                  )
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
                                  ),
                          )
                        : _canSubmit(q)
                        ? SprintConfidenceSubmitRow(
                            qType: q.qType,
                            enabled: !_submitting,
                            onSubmit: (code) {
                              _cueTap();
                              _submit(confidence: code);
                            },
                          )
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
}

/// Isolated 1 Hz stopwatch display so ticking never rebuilds `SprintRunnerScreen`,
/// and no periodic timer runs at all when `showStopwatchProvider` is false.
class _SprintStopwatchChip extends ConsumerStatefulWidget {
  final Stopwatch watch;
  final Duration frozenElapsed;
  final bool isFrozen;
  final bool isRunning;
  final int? expectedSecs;
  final bool readOnly;

  const _SprintStopwatchChip({
    required this.watch,
    required this.frozenElapsed,
    required this.isFrozen,
    required this.isRunning,
    required this.expectedSecs,
    required this.readOnly,
  });

  @override
  ConsumerState<_SprintStopwatchChip> createState() =>
      _SprintStopwatchChipState();
}

class _SprintStopwatchChipState extends ConsumerState<_SprintStopwatchChip> {
  Timer? _timer;
  bool _visible = true;

  void _syncTimer() {
    final shouldTick = _visible && widget.isRunning;
    if (shouldTick && _timer == null) {
      _timer = Timer.periodic(const Duration(seconds: 1), (_) {
        if (mounted) setState(() {});
      });
    } else if (!shouldTick && _timer != null) {
      _timer?.cancel();
      _timer = null;
    }
  }

  @override
  void didUpdateWidget(covariant _SprintStopwatchChip oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncTimer();
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final visible = ref.watch(showStopwatchProvider);
    if (_visible != visible) {
      _visible = visible;
    }
    _syncTimer();
    if (!visible) return const SizedBox.shrink();

    final cs = Theme.of(context).colorScheme;
    final elapsed = widget.isFrozen
        ? widget.frozenElapsed
        : widget.watch.elapsed;
    final overTime =
        widget.expectedSecs != null &&
        !widget.readOnly &&
        !widget.isFrozen &&
        elapsed.inSeconds > widget.expectedSecs!;

    return Padding(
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
    );
  }
}
