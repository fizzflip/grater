import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';

const _errorTags = [
  ('CONCEPT_GAP', 'Concept'),
  ('FORGOT_FORMULA', 'Formula'),
  ('SILLY_CALC', 'Calc'),
  ('MISREAD', 'Misread'),
  ('MSQ_PARTIAL', 'MSQ-1'),
  ('TIME_PRESSURE', 'Time'),
];

class SprintRunnerScreen extends ConsumerStatefulWidget {
  final List<String> questionIds;
  final bool isActive;
  const SprintRunnerScreen({
    super.key,
    required this.questionIds,
    this.isActive = true,
  });

  @override
  ConsumerState<SprintRunnerScreen> createState() => _SprintRunnerScreenState();
}

class _SprintRunnerScreenState extends ConsumerState<SprintRunnerScreen> {
  int _index = 0;
  int _loadSeq = 0;
  rust_api.QuestionDetailDto? _q;
  final Stopwatch _watch = Stopwatch();
  Timer? _tickTimer;
  int? _mcqSelected;
  int _msqMask = 0;
  final TextEditingController _natCtrl = TextEditingController();
  String _confidence = 'SURE';
  bool _showSolution = false;
  bool _submitting = false;
  rust_api.AttemptVerdictDto? _verdict;
  String? _taggedError;
  String? _error;

  @override
  void initState() {
    super.initState();
    _loadCurrent();
  }

  @override
  void didUpdateWidget(covariant SprintRunnerScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    // AppShell mounts SprintRunnerScreen inside an IndexedStack, so launching
    // a new daily sprint or topic drill updates questionIds in place.
    if (!listEquals(oldWidget.questionIds, widget.questionIds)) {
      _index = 0;
      _loadCurrent();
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
    _stopTimer();
    _natCtrl.dispose();
    super.dispose();
  }

  void _startTickTimer() {
    _tickTimer?.cancel();
    _tickTimer = Timer.periodic(const Duration(seconds: 1), (_) {
      if (mounted) setState(() {});
    });
  }

  void _startTimer() {
    _stopTimer();
    _watch.reset();
    if (widget.isActive) {
      _watch.start();
      _startTickTimer();
    }
  }

  void _resumeTimer() {
    if (_tickTimer == null &&
        widget.isActive &&
        _q != null &&
        _verdict == null &&
        !_submitting &&
        _error == null) {
      _watch.start();
      _startTickTimer();
    }
  }

  void _stopTimer() {
    _tickTimer?.cancel();
    _tickTimer = null;
    _watch.stop();
  }

  Future<void> _loadCurrent() async {
    final seq = ++_loadSeq;
    _stopTimer();
    setState(() {
      _q = null;
      _verdict = null;
      _error = null;
      _taggedError = null;
      _showSolution = false;
      _submitting = false;
      _mcqSelected = null;
      _msqMask = 0;
      _natCtrl.clear();
      _confidence = 'SURE';
    });
    if (widget.questionIds.isEmpty) return;
    final targetId = widget.questionIds[_index];
    try {
      final q = await ref
          .read(bridgeProvider)
          .getQuestionDetail(questionId: targetId);
      if (!mounted || seq != _loadSeq) return;
      setState(() => _q = q);
      _startTimer();
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() => _error = '$e');
    }
  }

  bool _canSubmit(rust_api.QuestionDetailDto q) {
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
      'MCQ' => _mcqSelected == null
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

  Future<void> _submit({bool skip = false}) async {
    final q = _q;
    if (q == null || _verdict != null || _submitting) return;
    final responseJson =
        skip ? jsonEncode({'mode': 'skipped'}) : _buildResponseJson(q.qType);
    if (responseJson == null) {
      setState(() => _error = 'Enter or select an answer, or tap Skip.');
      return;
    }
    _stopTimer();
    setState(() {
      _submitting = true;
      _error = null;
    });
    final seq = _loadSeq;
    try {
      final verdict = await ref.read(bridgeProvider).submitAttempt(
            itemId: q.id,
            responseJson: responseJson,
            confidenceStr: _confidence,
            elapsedMs: BigInt.from(_watch.elapsedMilliseconds),
          );
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _verdict = verdict;
        _submitting = false;
      });
      // Keep Today & Analytics fresh inside IndexedStack.
      ref.invalidate(diagnosticsProvider);
      ref.invalidate(dailyPlanProvider);
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
      setState(() {
        _error = '$e';
        _submitting = false;
      });
    }
  }

  Future<void> _tagError(String tag) async {
    final verdict = _verdict;
    if (verdict == null) return;
    try {
      await ref
          .read(bridgeProvider)
          .tagAttemptError(attemptId: verdict.attemptId, errorTag: tag);
      if (!mounted) return;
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

  @override
  Widget build(BuildContext context) {
    final bridge = ref.watch(bridgeProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};

    if (widget.questionIds.isEmpty) {
      return Scaffold(
        appBar: AppBar(title: const Text('Sprint')),
        body: Center(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Text('No sprint queued yet.'),
              const SizedBox(height: 12),
              FilledButton(
                onPressed: () {
                  ref.read(tabIndexProvider.notifier).set(0);
                },
                child: const Text('Go to Today'),
              ),
            ],
          ),
        ),
      );
    }

    final q = _q;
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
                                    style:
                                        Theme.of(context).textTheme.titleMedium,
                                  ),
                                ),
                                Chip(label: Text(q.answerSource)),
                              ],
                            ),
                            Text(
                              q.sourceLabel,
                              style: Theme.of(context).textTheme.labelMedium,
                            ),
                            const Divider(height: 20),
                            AstView(
                              astJson: q.promptAst,
                              assetLoader: (id) =>
                                  bridge.getAssetBytes(assetId: id),
                            ),
                            if (_verdict == null) ...[
                              const SizedBox(height: 12),
                              if (q.qType == 'MCQ')
                                RadioGroup<int>(
                                  groupValue: _mcqSelected,
                                  onChanged: (v) {
                                    if (_submitting) return;
                                    setState(() {
                                      _mcqSelected = v;
                                      _error = null;
                                    });
                                  },
                                  child: Column(
                                    children: [
                                      for (var i = 0; i < 4; i++)
                                        RadioListTile<int>(
                                          value: i,
                                          enabled: !_submitting,
                                          title: Text(
                                            'Option ${String.fromCharCode(65 + i)}',
                                          ),
                                        ),
                                    ],
                                  ),
                                ),
                              if (q.qType == 'MSQ')
                                for (var i = 0; i < 4; i++)
                                  CheckboxListTile(
                                    value: ((_msqMask >> i) & 1) == 1,
                                    title: Text(
                                      'Option ${String.fromCharCode(65 + i)}',
                                    ),
                                    onChanged: _submitting
                                        ? null
                                        : (_) => setState(() {
                                              _msqMask ^= (1 << i);
                                              _error = null;
                                            }),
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
                                      Text(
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
                                      if (!_verdict!.isCorrect) ...[
                                        const SizedBox(height: 8),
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
                              const SizedBox(height: 12),
                              Row(
                                children: [
                                  Text(
                                    'Solution',
                                    style:
                                        Theme.of(context).textTheme.titleMedium,
                                  ),
                                  const Spacer(),
                                  TextButton(
                                    onPressed: () => setState(
                                      () => _showSolution = !_showSolution,
                                    ),
                                    child: Text(
                                      _showSolution ? 'Hide' : 'Show solution',
                                    ),
                                  ),
                                ],
                              ),
                              if (_showSolution)
                                AstView(
                                  astJson: q.solutionAst,
                                  assetLoader: (id) =>
                                      bridge.getAssetBytes(assetId: id),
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
                      if (_verdict == null)
                        SegmentedButton<String>(
                          segments: const [
                            ButtonSegment(value: 'SURE', label: Text('Sure')),
                            ButtonSegment(value: 'FIFTY', label: Text('50-50')),
                            ButtonSegment(value: 'GUESS', label: Text('Guess')),
                          ],
                          selected: {_confidence},
                          onSelectionChanged: _submitting
                              ? null
                              : (s) => setState(() => _confidence = s.first),
                        ),
                      const SizedBox(height: 8),
                      Row(
                        children: [
                          IconButton(
                            onPressed: _index > 0 ? _previous : null,
                            icon: const Icon(Icons.chevron_left),
                          ),
                          const Spacer(),
                          if (_verdict == null) ...[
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
                                  : () => ref
                                      .read(tabIndexProvider.notifier)
                                      .set(0),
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

    return Scaffold(
      appBar: AppBar(
        title: Text('Sprint (${_index + 1}/${widget.questionIds.length})'),
        actions: [
          Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Center(
              child: Text(
                '${_watch.elapsed.inMinutes.toString().padLeft(2, '0')}:'
                '${(_watch.elapsed.inSeconds % 60).toString().padLeft(2, '0')}',
              ),
            ),
          ),
        ],
      ),
      body: questionPane,
    );
  }
}
