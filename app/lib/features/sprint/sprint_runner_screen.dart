import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/feedback_cue.dart';
import '../../widgets/question_bookmark_note_bar.dart';
import '../../widgets/question_widgets.dart';
import '../../widgets/shared_components.dart';
import 'saved_attempts_review_route.dart';
import 'sprint_inputs.dart';
import 'sprint_jump_sheet.dart';
import 'sprint_models.dart';
import 'sprint_runner_chrome.dart';
import 'sprint_session_controller.dart';
import 'sprint_summary_sheet.dart';
import 'sprint_verdict_card.dart';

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

class _StaleSessionException implements Exception {
  const _StaleSessionException();
}

class _SprintRunnerScreenState extends ConsumerState<SprintRunnerScreen>
    with WidgetsBindingObserver {
  final SprintSessionController _ctrl = SprintSessionController();
  final TextEditingController _natCtrl = TextEditingController();
  int _index = 0;
  int _tagSeq = 0;
  rust_api.QuestionDetailDto? _q;
  List<Map<String, dynamic>>? _promptImages;
  List<Map<String, dynamic>>? _promptText;
  List<Map<String, dynamic>>? _solutionBlocks;
  List<String>? _optionLabels;
  int? _mcqSelected;
  int _msqMask = 0;
  bool _showSolution = false;
  bool _submitting = false;
  rust_api.AttemptVerdictDto? _verdict;
  String? _taggedError;
  String? _error;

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

  bool get _hasEditableQuestion {
    final q = _q;
    return q != null &&
        !_ctrl.isReadOnly(q) &&
        _verdict == null &&
        !_submitting;
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    final resumed = state == AppLifecycleState.resumed;
    if (_ctrl.appResumed == resumed) return;
    _ctrl.appResumed = resumed;
    if (resumed) {
      _ctrl.resumeTimer(
        isActive: widget.isActive,
        hasEditableQuestion: _hasEditableQuestion,
      );
    } else {
      _ctrl.stopTimer();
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
      _ctrl.resetForNewQueue();
      _index = _clampedInitialIndex();
      _loadCurrent();
    } else if (indexChanged) {
      final target = _clampedInitialIndex();
      if (target != _index) {
        _index = target;
        _loadCurrent();
      }
    }
    if (oldWidget.isActive != widget.isActive) {
      if (widget.isActive) {
        _ctrl.resumeTimer(
          isActive: widget.isActive,
          hasEditableQuestion: _hasEditableQuestion,
        );
      } else {
        _ctrl.stopTimer();
      }
    }
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _ctrl.stopTimer();
    _natCtrl.dispose();
    super.dispose();
  }

  bool _hasOptionText() => _optionLabels != null && _optionLabels!.isNotEmpty;

  void _cacheQuestionAst(rust_api.QuestionDetailDto q) {
    final decoded = decodeQuestionAst(
      promptAst: q.promptAst,
      solutionAst: q.solutionAst,
      optionsJson: q.optionsJson,
      questionId: q.id,
    );
    _promptImages = decoded.promptImages;
    _promptText = decoded.promptText;
    _solutionBlocks = decoded.solutionBlocks;
    _optionLabels = decoded.optionLabels;
  }

  Future<void> _loadCurrent() async {
    final seq = _ctrl.nextLoadSeq();
    _ctrl.stopTimer();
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
      _ctrl.frozenElapsed = Duration.zero;
    });
    if (widget.questionIds.isEmpty) return;
    final targetId = widget.questionIds[_index];
    try {
      final q = await ref
          .read(bridgeProvider)
          .getQuestionDetail(questionId: targetId);
      if (!mounted || !_ctrl.isCurrentSeq(seq)) return;
      _cacheQuestionAst(q);
      final saved = _ctrl.savedAttempts[q.id];
      if (saved != null) {
        _natCtrl.text = saved.natText;
        setState(() {
          _q = q;
          _mcqSelected = saved.mcqSelected;
          _msqMask = saved.msqMask;
          _ctrl.frozenElapsed = saved.elapsed;
          _verdict = saved.verdict;
          _taggedError = saved.taggedError;
          _showSolution = saved.showSolution;
        });
        return;
      }
      final readOnly = _ctrl.isReadOnly(q);
      setState(() {
        _q = q;
        _showSolution = readOnly;
      });
      if (!readOnly) {
        _ctrl.startTimer(isActive: widget.isActive);
      }
    } catch (e) {
      if (!mounted || !_ctrl.isCurrentSeq(seq)) return;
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

  Future<String> _ensureSessionId(int seq) async {
    final existing = _ctrl.activeSessionId;
    if (existing != null && !_ctrl.sessionFinished) return existing;
    final bridge = ref.read(bridgeProvider);
    final mode = ref.read(sprintSessionModeProvider) ?? 'DAILY_SPRINT';
    final sid = await bridge.startSprintSession(mode: mode);
    if (!mounted || !_ctrl.isCurrentSeq(seq)) {
      // Finalize orphaned empty session created for a superseded queue load.
      bridge.finishSprintSession(sessionId: sid).catchError((Object e) {
        if (kDebugMode) {
          debugPrint('Failed to close stale sprint session $sid: $e');
        }
      });
      throw const _StaleSessionException();
    }
    _ctrl.activeSessionId = sid;
    _ctrl.sessionFinished = false;
    return sid;
  }

  Future<void> _finalizeSessionIfActive() async {
    final sid = _ctrl.activeSessionId;
    if (sid == null || _ctrl.sessionFinished || _ctrl.savedAttempts.isEmpty) {
      return;
    }
    _ctrl.sessionFinished = true;
    final tracked = ref.read(activeSprintSessionProvider);
    if (tracked != null && tracked.sessionId == sid) {
      await finishActiveSprintSession(ref);
      return;
    }
    try {
      await ref.read(bridgeProvider).finishSprintSession(sessionId: sid);
      markOrInvalidateTabs(ref, history: true);
    } catch (e) {
      _ctrl.sessionFinished = false;
      if (kDebugMode) {
        debugPrint('Failed to finish sprint session $sid: $e');
      }
    }
  }

  Future<void> _submit({bool skip = false, String confidence = 'SURE'}) async {
    final q = _q;
    if (q == null || _ctrl.isReadOnly(q) || _verdict != null || _submitting) {
      return;
    }
    final responseJson = skip
        ? jsonEncode({'mode': 'skipped'})
        : _ctrl.buildResponseJson(
            q.qType,
            mcqSelected: _mcqSelected,
            msqMask: _msqMask,
            natText: _natCtrl.text,
          );
    if (responseJson == null) {
      setState(() => _error = 'Enter or select an answer, or tap Skip.');
      return;
    }
    _ctrl.stopTimer();
    final elapsed = _ctrl.watch.elapsed;
    setState(() {
      _submitting = true;
      _error = null;
    });
    final seq = _ctrl.currentLoadSeq;
    try {
      final sessionId = await _ensureSessionId(seq);
      if (!mounted || !_ctrl.isCurrentSeq(seq)) return;
      final verdict = await ref
          .read(bridgeProvider)
          .submitAttempt(
            sessionId: sessionId,
            itemId: q.id,
            responseJson: responseJson,
            confidenceStr: confidence,
            elapsedMs: BigInt.from(elapsed.inMilliseconds),
          );
      if (!mounted || !_ctrl.isCurrentSeq(seq)) return;
      _ctrl.savedAttempts[q.id] = SavedAttempt(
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
      if (_ctrl.activeSessionId == sessionId && !_ctrl.sessionFinished) {
        ref
            .read(activeSprintSessionProvider.notifier)
            .set(
              ActiveSprintSession(
                sessionId: sessionId,
                savedCount: _ctrl.savedAttempts.length,
                totalCount: widget.questionIds.length,
              ),
            );
      }
      setState(() {
        _verdict = verdict;
        _ctrl.frozenElapsed = elapsed;
        _submitting = false;
      });
      _cueSuccess();
      markOrInvalidateTabs(ref, today: true, analytics: true);
    } on _StaleSessionException {
      return;
    } catch (e) {
      if (!mounted || !_ctrl.isCurrentSeq(seq)) return;
      setState(() {
        _error = '$e';
        _submitting = false;
      });
      _ctrl.resumeTimer(
        isActive: widget.isActive,
        hasEditableQuestion: _hasEditableQuestion,
      );
    }
  }

  Future<void> _tagErrorForAttempt(
    String itemId,
    String attemptId,
    String tag,
  ) async {
    final seq = ++_tagSeq;
    await ref
        .read(bridgeProvider)
        .tagAttemptError(attemptId: attemptId, errorTag: tag);
    _ctrl.updateTaggedError(itemId, tag);
    if (mounted && seq == _tagSeq && _q?.id == itemId) {
      setState(() {
        _taggedError = tag;
        _error = null;
      });
    }
    if (mounted) {
      markOrInvalidateTabs(ref, analytics: true);
    }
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
      _ctrl.updateShowSolution(q.id, next);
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
      savedCount: _ctrl.savedAttempts.length,
      totalCount: widget.questionIds.length,
    );
    if (confirmed && context.mounted) {
      _ctrl.stopTimer();
      await _finalizeSessionIfActive();
      if (!context.mounted) return;
      exitSprintToTab(ref);
    }
  }

  Future<void> _finishSprint(BuildContext context) async {
    await _finalizeSessionIfActive();
    if (!context.mounted) return;
    final cs = Theme.of(context).colorScheme;
    final originTab = ref.read(sprintOriginTabProvider);
    final nav = Navigator.of(context);
    final bridge = ref.read(bridgeProvider);
    final questionIds = List.of(widget.questionIds);
    final targetRetention =
        ref.read(dailyPlanProvider).value?.targetRetention ?? 0.90;
    final savedList = _ctrl.orderedSavedAttempts(questionIds);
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
    final elapsed = _ctrl.totalSavedElapsedMs;
    final backTooltip = switch (originTab) {
      0 => 'Back to Today',
      3 => 'Back to Progress',
      _ => 'Back to question',
    };

    Future<void> safeTag(String itemId, String attemptId, String tag) async {
      await bridge.tagAttemptError(attemptId: attemptId, errorTag: tag);
      if (mounted) {
        markOrInvalidateTabs(ref, analytics: true);
      }
    }

    void openReview(int initialIndex) {
      nav.push<void>(
        MaterialPageRoute<void>(
          builder: (_) => SavedAttemptsReviewRoute(
            attempts: savedList,
            initialIndex: initialIndex,
            questionIds: questionIds,
            backTooltip: backTooltip,
            originTab: originTab,
            onTag: safeTag,
          ),
        ),
      );
    }

    var handledByAction = false;
    void closeAndExit(BuildContext sheetCtx, int destTab) {
      handledByAction = true;
      Navigator.pop(sheetCtx);
      if (mounted) {
        exitSprintToTab(ref, targetTab: destTab);
      }
    }

    await showModalBottomSheet<void>(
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
          totalQuestions: questionIds.length,
          targetRetention: targetRetention,
          scrollController: controller,
          onReviewAnswers: savedList.isEmpty
              ? null
              : () {
                  final startIdx = savedList.indexWhere(
                    (a) => !a.verdict.isCorrect && !a.verdict.isSkipped,
                  );
                  closeAndExit(ctx, originTab);
                  openReview(startIdx < 0 ? 0 : startIdx);
                },
          onReviewIndex: savedList.isEmpty
              ? null
              : (i) {
                  closeAndExit(ctx, originTab);
                  openReview(i);
                },
          onClose: () => closeAndExit(ctx, originTab),
          onViewProgress: () => closeAndExit(ctx, 3),
        ),
      ),
    );
    if (!handledByAction && mounted) {
      exitSprintToTab(ref, targetTab: originTab);
    }
  }

  @override
  Widget build(BuildContext context) {
    // Stay synchronized if AppShell Back, window exit, or Reset clears the session.
    ref.listen<ActiveSprintSession?>(activeSprintSessionProvider, (prev, next) {
      if (prev != null && next == null) {
        _ctrl.onExternalSessionCleared(prev.sessionId);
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
    final readOnly = q != null && _ctrl.isReadOnly(q);
    final progressValue = (_index + 1) / widget.questionIds.length;
    final isLast = _index + 1 >= widget.questionIds.length;
    final timerRunning =
        widget.isActive && _ctrl.appResumed && _hasEditableQuestion;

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
          SprintStopwatchChip(
            watch: _ctrl.watch,
            frozenElapsed: _ctrl.frozenElapsed,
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
                ? _error == null
                      ? const Center(child: CircularProgressIndicator())
                      : AsyncErrorRetryView(
                          message: 'Failed to load question: $_error',
                          onRetry: _loadCurrent,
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
                              SprintRunnerHeader(
                                question: q,
                                topicTitle: titles[q.topicId] ?? q.topicId,
                                index: _index,
                                total: widget.questionIds.length,
                                onOpenJumpSheet: () => showSprintJumpSheet(
                                  context,
                                  questionIds: widget.questionIds,
                                  currentIndex: _index,
                                  savedAttempts: _ctrl.savedAttempts,
                                  onJump: (i) {
                                    if (i == _index) return;
                                    setState(() => _index = i);
                                    _loadCurrent();
                                  },
                                ),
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
                                ],
                              ],
                              if (!readOnly && _hasOptionText()) ...[
                                const SizedBox(height: GraterTokens.lg),
                                SprintFullTextOptions(
                                  qType: q.qType,
                                  labels: _optionLabels!,
                                  mcqSelected: _mcqSelected,
                                  msqMask: _msqMask,
                                  enabled: _verdict == null && !_submitting,
                                  onSelect: (i) => _selectOption(q, i),
                                ),
                              ],
                              if (_verdict != null) ...[
                                const SizedBox(height: GraterTokens.lg),
                                SprintVerdictCard(
                                  verdict: _verdict!,
                                  elapsed: _ctrl.frozenElapsed,
                                  taggedError: _taggedError,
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
                                if (q.repeatOf != null) ...[
                                  const SizedBox(height: GraterTokens.sm),
                                  Align(
                                    alignment: Alignment.centerLeft,
                                    child: RepeatOfBadge(
                                      repeatQuestionId: q.repeatOf!,
                                      topicId: q.topicId,
                                      topicTitle:
                                          titles[q.topicId] ?? q.topicId,
                                      originTab: ref.read(
                                        sprintOriginTabProvider,
                                      ),
                                    ),
                                  ),
                                ],
                                const SizedBox(height: GraterTokens.sm),
                                QuestionBookmarkNoteBar(itemId: q.id),
                                const SizedBox(height: GraterTokens.sm),
                                QuestionActionBar(
                                  topicId: q.topicId,
                                  topicTitle: titles[q.topicId] ?? q.topicId,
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
          : SprintBottomBar(
              question: q,
              readOnly: readOnly,
              hasVerdict: _verdict != null,
              hasOptionText: _hasOptionText(),
              isLast: isLast,
              submitting: _submitting,
              mcqSelected: _mcqSelected,
              msqMask: _msqMask,
              natController: _natCtrl,
              canSubmit: () => _ctrl.canSubmit(
                q,
                mcqSelected: _mcqSelected,
                msqMask: _msqMask,
                natText: _natCtrl.text,
              ),
              onSelectOption: (i) => _selectOption(q, i),
              onSubmitConfidence: (code) {
                _cueTap();
                _submit(confidence: code);
              },
              onSkip: () => _submit(skip: true),
              onNextOrFinish: isLast ? () => _finishSprint(context) : _next,
            ),
    );
  }
}
