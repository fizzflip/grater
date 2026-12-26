import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import 'answer_review_screen.dart';
import 'sprint_summary_screen.dart';

const _errorTags = [
  ('CONCEPT_GAP', 'Concept'),
  ('FORGOT_FORMULA', 'Formula'),
  ('SILLY_CALC', 'Calc'),
  ('MISREAD', 'Misread'),
  ('MSQ_PARTIAL', 'MSQ-1'),
  ('TIME_PRESSURE', 'Time'),
];

class _SavedAttempt {
  final int? mcqSelected;
  final int msqMask;
  final String natText;
  final String itemId;
  final String confidence;
  final String qType;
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
        topicTitle: topicTitle,
        elapsed: elapsed,
        verdict: verdict,
        taggedError: taggedError ?? this.taggedError,
        showSolution: showSolution ?? this.showSolution,
      );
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
  rust_api.QuestionDetailDto? _q;
  List<Map<String, dynamic>>? _promptImages;
  List<Map<String, dynamic>>? _promptText;
  List<Map<String, dynamic>>? _solutionBlocks;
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

  String _formatDuration(Duration d) {
    final mins = d.inMinutes.toString().padLeft(2, '0');
    final secs = (d.inSeconds % 60).toString().padLeft(2, '0');
    return '$mins:$secs';
  }

  String _answerSourceLabel(String raw) => switch (raw) {
    'OFFICIAL' => 'Official key',
    'DERIVED' => 'Derived',
    'DISCREPANCY' => 'Disputed',
    'EXCLUDED' => 'Excluded',
    _ => raw,
  };

  void _cacheQuestionAst(rust_api.QuestionDetailDto q) {
    final prompt = decodeAstBlocks(q.promptAst);
    if (prompt == null) {
      _promptImages = null;
      _promptText = null;
    } else {
      final images = <Map<String, dynamic>>[];
      final rest = <Map<String, dynamic>>[];
      for (final block in prompt) {
        if (block['t'] == 'asset_image') {
          images.add(block);
        } else {
          rest.add(block);
        }
      }
      if (images.isEmpty) {
        _promptImages = null;
        _promptText = prompt;
      } else {
        _promptImages = images;
        _promptText = rest.isEmpty ? null : rest;
      }
    }
    _solutionBlocks = decodeAstBlocks(q.solutionAst);
  }

  Future<void> _loadCurrent({bool forceFresh = false}) async {
    final seq = ++_loadSeq;
    _stopTimer();
    setState(() {
      _q = null;
      _promptImages = null;
      _promptText = null;
      _solutionBlocks = null;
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
    haptics: ref.read(hapticsEnabledProvider),
    sound: ref.read(soundEnabledProvider),
  );

  String _optionLabel(rust_api.QuestionDetailDto q, int i) {
    final raw = q.optionsJson;
    if (raw != null && raw.isNotEmpty) {
      try {
        final decoded = jsonDecode(raw);
        if (decoded is List && i < decoded.length) {
          return decoded[i].toString();
        }
        if (decoded is Map) {
          final key = String.fromCharCode(65 + i);
          final v = decoded[key] ?? decoded[i.toString()];
          if (v != null) return v.toString();
        }
      } catch (_) {}
    }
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
      final verdict = await ref
          .read(bridgeProvider)
          .submitAttempt(
            itemId: q.id,
            responseJson: responseJson,
            confidenceStr: confidence ?? _confidence,
            elapsedMs: BigInt.from(elapsed.inMilliseconds),
          );
      if (!mounted || seq != _loadSeq) return;
      _savedAttempts[q.id] = _SavedAttempt(
        mcqSelected: _mcqSelected,
        msqMask: _msqMask,
        natText: _natCtrl.text,
        itemId: q.id,
        confidence: confidence ?? _confidence,
        qType: q.qType,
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
      FeedbackCue.success(
        haptics: ref.read(hapticsEnabledProvider),
        sound: ref.read(soundEnabledProvider),
      );
      // Keep Today & Analytics fresh inside IndexedStack.
      ref.invalidate(diagnosticsProvider);
      ref.invalidate(dailyPlanProvider);
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _error = '$e';
        _submitting = false;
      });
      _resumeTimer();
    }
  }

  Future<void> _tagError(String tag) async {
    final verdict = _verdict;
    final q = _q;
    if (verdict == null || q == null) return;
    try {
      await ref
          .read(bridgeProvider)
          .tagAttemptError(attemptId: verdict.attemptId, errorTag: tag);
      if (!mounted) return;
      final prev = _savedAttempts[q.id];
      if (prev != null) {
        _savedAttempts[q.id] = prev.copyWith(taggedError: tag);
      }
      setState(() {
        _taggedError = tag;
        _error = null;
      });
      ref.invalidate(diagnosticsProvider);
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

  void _previous() {
    if (_index > 0) {
      _index--;
      _loadCurrent();
    }
  }

  void _retryCurrent() {
    _loadCurrent(forceFresh: true);
  }

  @override
  Widget build(BuildContext context) {
    final bridge = ref.watch(bridgeProvider);
    final assetCache = ref.watch(astAssetCacheProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};

    if (widget.questionIds.isEmpty) {
      final cs = Theme.of(context).colorScheme;
      final tt = Theme.of(context).textTheme;
      return Scaffold(
        appBar: AppBar(title: const Text('Sprint')),
        body: ResponsiveColumn(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              const SizedBox(height: GraterTokens.section),
              PhosphorIcon(
                PhosphorIconsFill.listChecks,
                size: 40,
                color: cs.primary,
              ),
              const SizedBox(height: GraterTokens.lg),
              Text('No active sprint queue', style: tt.headlineMedium),
              const SizedBox(height: GraterTokens.sm),
              Text(
                'Start a Daily Sprint from Today or drill a topic from Progress.',
                style: tt.bodyMedium,
              ),
              const SizedBox(height: GraterTokens.lg),
              FilledButton.icon(
                onPressed: () => ref.read(tabIndexProvider.notifier).set(0),
                icon: PhosphorIcon(PhosphorIconsFill.play, size: 18),
                label: const Text('Go to Today'),
              ),
            ],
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

    final questionPane = q == null
        ? Center(
            child: _error == null
                ? const CircularProgressIndicator()
                : Text('Error: $_error'),
          )
        : Column(
            children: [
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.all(16),
                  children: [
                    Center(
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 760),
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            Row(
                              mainAxisAlignment: MainAxisAlignment.spaceBetween,
                              children: [
                                Expanded(
                                  child: Text(
                                    '${titles[q.topicId] ?? q.topicId} · ${q.qType}'
                                    '${q.marks != null ? ' · ${q.marks}m' : ''}',
                                    style: Theme.of(
                                      context,
                                    ).textTheme.titleMedium,
                                  ),
                                ),
                                Chip(
                                  label: Text(
                                    _answerSourceLabel(q.answerSource),
                                  ),
                                ),
                              ],
                            ),
                            Text(
                              '${q.sourceLabel}'
                              '${q.negMarks < 0 ? ' · ${q.negMarks.toStringAsFixed(2)} neg' : ''}'
                              ' · target ${_formatDuration(Duration(seconds: q.expectedSecs.toInt()))}',
                              style: Theme.of(context).textTheme.labelMedium,
                            ),
                            if (readOnly) ...[
                              const SizedBox(height: 10),
                              Card(
                                color: Colors.orange.withValues(alpha: 0.14),
                                child: Padding(
                                  padding: const EdgeInsets.all(12),
                                  child: Row(
                                    children: [
                                      const Icon(Icons.info_outline, size: 20),
                                      const SizedBox(width: 8),
                                      Expanded(
                                        child: Text(
                                          q.deprecated2027
                                              ? 'Deprecated for GATE 2027 — read-only'
                                              : 'No verified official key — read-only',
                                        ),
                                      ),
                                    ],
                                  ),
                                ),
                              ),
                            ],
                            const Divider(height: 20),
                            if (_promptImages == null)
                              AstView(
                                astJson: q.promptAst,
                                predecodedBlocks: _promptText,
                                assetLoader: (id) =>
                                    bridge.getAssetBytes(assetId: id),
                                assetCache: assetCache,
                              )
                            else
                              Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  CropPaperFrame(
                                    child: AstView(
                                      astJson: '',
                                      predecodedBlocks: _promptImages,
                                      assetLoader: (id) =>
                                          bridge.getAssetBytes(assetId: id),
                                      assetCache: assetCache,
                                    ),
                                  ),
                                  if (_promptText != null)
                                    ExpansionTile(
                                      tilePadding: EdgeInsets.zero,
                                      title: const Text('Show question text'),
                                      children: [
                                        AstView(
                                          astJson: '',
                                          predecodedBlocks: _promptText,
                                          assetLoader: (id) =>
                                              bridge.getAssetBytes(assetId: id),
                                          assetCache: assetCache,
                                        ),
                                      ],
                                    ),
                                ],
                              ),
                            if (_verdict == null && !readOnly) ...[
                              const SizedBox(height: 12),
                              Builder(
                                builder: (ctx) {
                                  final wide =
                                      MediaQuery.sizeOf(ctx).width >=
                                      GraterTokens.wideBreakpoint;
                                  if (!wide) {
                                    return Column(
                                      children: [
                                        if (q.qType == 'MCQ')
                                          RadioGroup<int>(
                                            groupValue: _mcqSelected,
                                            onChanged: (v) {
                                              if (_submitting) return;
                                              setState(() {
                                                _mcqSelected = v;
                                                _error = null;
                                              });
                                              _cueTap();
                                            },
                                            child: Column(
                                              children: [
                                                for (var i = 0; i < 4; i++)
                                                  RadioListTile<int>(
                                                    value: i,
                                                    enabled: !_submitting,
                                                    title: Text(
                                                      _optionLabel(q, i),
                                                    ),
                                                  ),
                                              ],
                                            ),
                                          ),
                                        if (q.qType == 'MSQ')
                                          for (var i = 0; i < 4; i++)
                                            CheckboxListTile(
                                              value: ((_msqMask >> i) & 1) == 1,
                                              title: Text(_optionLabel(q, i)),
                                              onChanged: _submitting
                                                  ? null
                                                  : (_) {
                                                      setState(() {
                                                        _msqMask ^= (1 << i);
                                                        _error = null;
                                                      });
                                                      _cueTap();
                                                    },
                                            ),
                                      ],
                                    );
                                  }
                                  return RadioGroup<int>(
                                    groupValue: _mcqSelected,
                                    onChanged: (v) {
                                      if (_submitting) return;
                                      setState(() {
                                        _mcqSelected = v;
                                        _error = null;
                                      });
                                    },
                                    child: LayoutBuilder(
                                      builder: (_, box) {
                                        const gap = GraterTokens.sm;
                                        final cellWidth =
                                            (box.maxWidth - gap) / 2;
                                        return Wrap(
                                          spacing: gap,
                                          runSpacing: gap,
                                          children: [
                                            for (var i = 0; i < 4; i++)
                                              SizedBox(
                                                width: cellWidth,
                                                child: GraterCard(
                                                  padding: const EdgeInsets.all(
                                                    GraterTokens.md,
                                                  ),
                                                  onTap: _submitting
                                                      ? null
                                                      : () => setState(() {
                                                          if (q.qType ==
                                                              'MCQ') {
                                                            _mcqSelected = i;
                                                          } else if (q.qType ==
                                                              'MSQ') {
                                                            _msqMask ^=
                                                                (1 << i);
                                                          }
                                                          _error = null;
                                                        }),
                                                  surfaceColor:
                                                      (q.qType == 'MCQ' &&
                                                              _mcqSelected ==
                                                                  i) ||
                                                          (q.qType == 'MSQ' &&
                                                              ((_msqMask >> i) &
                                                                      1) ==
                                                                  1)
                                                      ? Theme.of(ctx)
                                                            .colorScheme
                                                            .secondaryContainer
                                                      : null,
                                                  child: Row(
                                                    crossAxisAlignment:
                                                        CrossAxisAlignment
                                                            .center,
                                                    children: [
                                                      if (q.qType == 'MCQ')
                                                        Radio<int>(value: i)
                                                      else
                                                        Checkbox(
                                                          value:
                                                              ((_msqMask >> i) &
                                                                  1) ==
                                                              1,
                                                          onChanged: _submitting
                                                              ? null
                                                              : (_) => setState(
                                                                  () =>
                                                                      _msqMask ^=
                                                                          (1 <<
                                                                          i),
                                                                ),
                                                        ),
                                                      const SizedBox(
                                                        width: GraterTokens.sm,
                                                      ),
                                                      Expanded(
                                                        child: Text(
                                                          _optionLabel(q, i),
                                                          style: Theme.of(ctx)
                                                              .textTheme
                                                              .bodyMedium,
                                                        ),
                                                      ),
                                                    ],
                                                  ),
                                                ),
                                              ),
                                          ],
                                        );
                                      },
                                    ),
                                  );
                                },
                              ),
                              if (q.qType == 'NAT')
                                TextField(
                                  controller: _natCtrl,
                                  enabled: !_submitting,
                                  onChanged: (_) =>
                                      setState(() => _error = null),
                                  keyboardType:
                                      const TextInputType.numberWithOptions(
                                        decimal: true,
                                        signed: true,
                                      ),
                                  decoration: const InputDecoration(
                                    labelText: 'Numerical Answer (NAT)',
                                    border: OutlineInputBorder(),
                                  ),
                                ),
                            ],
                            if (_verdict != null) ...[
                              const SizedBox(height: 12),
                              Card(
                                color: _verdict!.isSkipped
                                    ? Colors.amber.withValues(alpha: 0.14)
                                    : _verdict!.isCorrect
                                    ? Colors.green.withValues(alpha: 0.12)
                                    : Colors.red.withValues(alpha: 0.12),
                                child: Padding(
                                  padding: const EdgeInsets.all(12),
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Row(
                                        children: [
                                          Expanded(
                                            child: Text(
                                              _verdict!.isSkipped
                                                  ? 'Skipped (0.0 marks)'
                                                  : _verdict!.isCorrect
                                                  ? 'Correct (+${_verdict!.scoreDelta.toStringAsFixed(2)}) · next in ${_verdict!.nextIntervalDays.toStringAsFixed(1)}d'
                                                  : 'Incorrect (${_verdict!.scoreDelta.toStringAsFixed(2)})'
                                                        '${_verdict!.falseMastery ? ' · FALSE MASTERY' : ''}',
                                              style: const TextStyle(
                                                fontWeight: FontWeight.bold,
                                              ),
                                            ),
                                          ),
                                          Row(
                                            mainAxisSize: MainAxisSize.min,
                                            children: [
                                              TextButton.icon(
                                                onPressed: () {
                                                  final cur = _q;
                                                  final verdict = _verdict;
                                                  if (cur == null ||
                                                      verdict == null) {
                                                    return;
                                                  }
                                                  Navigator.of(
                                                    context,
                                                  ).push<void>(
                                                    MaterialPageRoute<void>(
                                                      builder: (_) => AnswerReviewScreen(
                                                        question: cur,
                                                        verdict: verdict,
                                                        confidence:
                                                            _savedAttempts[cur
                                                                    .id]
                                                                ?.confidence ??
                                                            _confidence,
                                                        elapsedMs:
                                                            _frozenElapsed
                                                                .inMilliseconds,
                                                        taggedError:
                                                            _savedAttempts[cur
                                                                    .id]
                                                                ?.taggedError ??
                                                            _taggedError,
                                                        index: _index,
                                                        total: widget
                                                            .questionIds
                                                            .length,
                                                        topicTitle:
                                                            titles[cur
                                                                .topicId] ??
                                                            cur.topicId,
                                                        assetLoader: (id) =>
                                                            bridge
                                                                .getAssetBytes(
                                                                  assetId: id,
                                                                ),
                                                        assetCache: assetCache,
                                                        onTag: _tagError,
                                                        onNext:
                                                            _index + 1 <
                                                                widget
                                                                    .questionIds
                                                                    .length
                                                            ? () {
                                                                Navigator.pop(
                                                                  context,
                                                                );
                                                                _next();
                                                              }
                                                            : null,
                                                      ),
                                                    ),
                                                  );
                                                },
                                                icon: PhosphorIcon(
                                                  PhosphorIconsFill.notePencil,
                                                  size: 16,
                                                ),
                                                label: const Text('Review'),
                                              ),
                                              TextButton.icon(
                                                onPressed: _retryCurrent,
                                                icon: const Icon(
                                                  Icons.refresh,
                                                  size: 16,
                                                ),
                                                label: const Text('Retry'),
                                              ),
                                            ],
                                          ),
                                        ],
                                      ),
                                      if (!_verdict!.isCorrect) ...[
                                        const SizedBox(height: 6),
                                        Text(
                                          _verdict!.isSkipped
                                              ? 'Why did you skip?'
                                              : 'Tag root cause (1-tap)',
                                          style: Theme.of(
                                            context,
                                          ).textTheme.labelMedium,
                                        ),
                                        const SizedBox(height: 6),
                                        Wrap(
                                          spacing: 6,
                                          runSpacing: 6,
                                          children: [
                                            for (final (code, label)
                                                in _errorTags)
                                              ChoiceChip(
                                                label: Text(label),
                                                selected: _taggedError == code,
                                                onSelected: (_) =>
                                                    _tagError(code),
                                              ),
                                          ],
                                        ),
                                      ],
                                    ],
                                  ),
                                ),
                              ),
                            ],
                            if (_verdict != null || readOnly) ...[
                              const SizedBox(height: 12),
                              Row(
                                children: [
                                  Text(
                                    'Solution',
                                    style: Theme.of(
                                      context,
                                    ).textTheme.titleMedium,
                                  ),
                                  const Spacer(),
                                  TextButton(
                                    onPressed: _toggleSolution,
                                    child: Text(
                                      _showSolution ? 'Hide' : 'Show solution',
                                    ),
                                  ),
                                ],
                              ),
                              if (_showSolution)
                                AstView(
                                  astJson: q.solutionAst,
                                  predecodedBlocks: _solutionBlocks,
                                  assetLoader: (id) =>
                                      bridge.getAssetBytes(assetId: id),
                                  assetCache: assetCache,
                                ),
                            ],
                            if (_error != null)
                              Padding(
                                padding: const EdgeInsets.only(top: 12),
                                child: Text(
                                  'Error: $_error',
                                  style: TextStyle(
                                    color: Theme.of(context).colorScheme.error,
                                  ),
                                ),
                              ),
                          ],
                        ),
                      ),
                    ),
                  ],
                ),
              ),
              SafeArea(
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 8, 12, 12),
                  child: Column(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      if (_verdict == null && !readOnly)
                        Wrap(
                          alignment: WrapAlignment.center,
                          spacing: GraterTokens.sm,
                          children: [
                            for (final (code, label, icon) in const [
                              ('GUESS', 'Guess', PhosphorIconsFill.diceFour),
                              ('FIFTY', '50-50', PhosphorIconsFill.scales),
                              ('SURE', 'Sure', PhosphorIconsFill.checkCircle),
                            ])
                              ActionChip(
                                avatar: PhosphorIcon(icon, size: 15),
                                label: Text(label),
                                backgroundColor: _confidence == code
                                    ? Theme.of(
                                        context,
                                      ).colorScheme.secondaryContainer
                                    : null,
                                onPressed: _submitting
                                    ? null
                                    : () {
                                        _cueTap();
                                        _submit(confidence: code);
                                      },
                              ),
                          ],
                        ),
                      const SizedBox(height: 8),
                      Row(
                        children: [
                          IconButton(
                            onPressed: _index > 0 ? _previous : null,
                            icon: const Icon(Icons.chevron_left),
                          ),
                          const Spacer(),
                          if (_verdict == null && !readOnly) ...[
                            OutlinedButton(
                              onPressed: _submitting
                                  ? null
                                  : () => _submit(skip: true),
                              child: const Text('Skip'),
                            ),
                            const SizedBox(width: 8),
                            FilledButton(
                              onPressed: (_submitting || !_canSubmit(q))
                                  ? null
                                  : _submit,
                              child: const Text('Submit'),
                            ),
                          ] else
                            FilledButton.icon(
                              onPressed: _index + 1 < widget.questionIds.length
                                  ? _next
                                  : () => _finishSprint(context),
                              icon: Icon(
                                _index + 1 < widget.questionIds.length
                                    ? Icons.arrow_forward
                                    : Icons.check,
                              ),
                              label: Text(
                                _index + 1 < widget.questionIds.length
                                    ? 'Next'
                                    : 'Done',
                              ),
                            ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ],
          );

    final cs = Theme.of(context).colorScheme;
    final savedCount = _savedAttempts.length;
    return Scaffold(
      appBar: AppBar(
        title: Text('Sprint (${_index + 1}/${widget.questionIds.length})'),
        actions: [
          if (ref.watch(showStopwatchProvider))
            Padding(
              padding: const EdgeInsets.symmetric(horizontal: GraterTokens.sm),
              child: Center(
                child: Text(
                  _formatDuration(elapsed),
                  style: overTime
                      ? GraterTokens.captionMono.copyWith(color: cs.error)
                      : GraterTokens.captionMono,
                ),
              ),
            ),
          IconButton(
            tooltip: 'Sprint questions',
            icon: PhosphorIcon(PhosphorIconsFill.listChecks, size: 20),
            onPressed: () => _showQuestionJumpSheet(context),
          ),
          IconButton(
            tooltip: 'Exit sprint',
            icon: PhosphorIcon(PhosphorIconsFill.x, size: 20),
            onPressed: () => _showExitDialog(context, savedCount),
          ),
        ],
      ),
      body: questionPane,
    );
  }

  Future<void> _showQuestionJumpSheet(BuildContext context) async {
    await showModalBottomSheet<void>(
      context: context,
      showDragHandle: true,
      builder: (ctx) {
        final cs = Theme.of(ctx).colorScheme;
        return Padding(
          padding: const EdgeInsets.all(GraterTokens.lg),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                'Sprint questions',
                style: Theme.of(ctx).textTheme.titleMedium,
              ),
              const SizedBox(height: GraterTokens.xs),
              Text(
                'Jump back to any completed or skipped item',
                style: Theme.of(ctx).textTheme.bodySmall,
              ),
              const SizedBox(height: GraterTokens.md),
              Wrap(
                spacing: GraterTokens.sm,
                runSpacing: GraterTokens.sm,
                children: [
                  for (var i = 0; i < widget.questionIds.length; i++)
                    _jumpCell(ctx, i, cs),
                ],
              ),
              const SizedBox(height: GraterTokens.md),
              Wrap(
                spacing: GraterTokens.md,
                children: [
                  StatusBadge(label: 'Done'),
                  StatusBadge(label: 'Skipped'),
                  StatusBadge(label: 'Current'),
                  StatusBadge(label: 'Upcoming'),
                ],
              ),
              const SizedBox(height: GraterTokens.sm),
            ],
          ),
        );
      },
    );
  }

  Widget _jumpCell(BuildContext ctx, int i, ColorScheme cs) {
    final targetId = widget.questionIds[i];
    final saved = _savedAttempts[targetId];
    final isCurrent = i == _index;
    Color bg = cs.surfaceContainerHigh;
    Color fg = cs.onSurfaceVariant;
    if (isCurrent) {
      bg = cs.primaryContainer;
      fg = cs.onPrimaryContainer;
    } else if (saved != null) {
      if (saved.verdict.isSkipped) {
        bg = GraterTokens.warningContainer(
          Theme.of(ctx).brightness == Brightness.dark,
        );
        fg = GraterTokens.warning(Theme.of(ctx).brightness == Brightness.dark);
      } else if (saved.verdict.isCorrect) {
        bg = GraterTokens.successContainer(
          Theme.of(ctx).brightness == Brightness.dark,
        );
        fg = GraterTokens.success(Theme.of(ctx).brightness == Brightness.dark);
      } else {
        bg = cs.errorContainer;
        fg = cs.onErrorContainer;
      }
    }
    return SizedBox(
      width: 44,
      child: InkWell(
        onTap: () {
          Navigator.pop(ctx);
          setState(() => _index = i);
          _loadCurrent();
        },
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        child: Container(
          height: 44,
          alignment: Alignment.center,
          decoration: BoxDecoration(
            color: bg,
            borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
          ),
          child: Text(
            '${i + 1}',
            style: GraterTokens.mono(size: 13).copyWith(color: fg),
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
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Keep going'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Exit sprint'),
          ),
        ],
      ),
    );
    if (confirmed == true && context.mounted) {
      _stopTimer();
      ref
          .read(tabIndexProvider.notifier)
          .set(ref.read(sprintOriginTabProvider));
    }
  }

  void _finishSprint(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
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
      builder: (ctx) => DraggableScrollableSheet(
        expand: false,
        initialChildSize: 0.85,
        maxChildSize: 0.95,
        builder: (_, controller) => SprintSummarySheet(
          verdicts: verdicts,
          reviews: reviews,
          elapsedMs: elapsed,
          scrollController: controller,
          onReviewAnswers: savedList.isEmpty
              ? null
              : () async {
                  final first = savedList.firstWhere(
                    (a) => !a.verdict.isCorrect && !a.verdict.isSkipped,
                    orElse: () => savedList.first,
                  );
                  final idx = widget.questionIds.indexOf(first.itemId);
                  final bridgeRef = ref.read(bridgeProvider);
                  final q = _q?.id == first.itemId
                      ? _q!
                      : await bridgeRef.getQuestionDetail(
                          questionId: first.itemId,
                        );
                  if (!context.mounted) return;
                  Navigator.pop(ctx);
                  if (!context.mounted) return;
                  Navigator.of(context).push<void>(
                    MaterialPageRoute<void>(
                      builder: (_) => AnswerReviewScreen(
                        question: q,
                        verdict: first.verdict,
                        confidence: first.confidence,
                        taggedError: first.taggedError,
                        elapsedMs: first.elapsed.inMilliseconds,
                        index: idx < 0 ? 0 : idx,
                        total: widget.questionIds.length,
                        topicTitle: first.topicTitle,
                        assetLoader: (id) =>
                            bridgeRef.getAssetBytes(assetId: id),
                        assetCache: ref.read(astAssetCacheProvider),
                        onTag: (tag) async {
                          await bridgeRef.tagAttemptError(
                            attemptId: first.verdict.attemptId,
                            errorTag: tag,
                          );
                          final prev = _savedAttempts[first.itemId];
                          if (prev != null) {
                            _savedAttempts[first.itemId] = prev.copyWith(
                              taggedError: tag,
                            );
                          }
                        },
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
