import 'dart:convert';

import 'package:flutter/material.dart';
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
];

class SprintRunnerScreen extends ConsumerStatefulWidget {
  final List<String> questionIds;
  const SprintRunnerScreen({super.key, required this.questionIds});

  @override
  ConsumerState<SprintRunnerScreen> createState() => _SprintRunnerScreenState();
}

class _SprintRunnerScreenState extends ConsumerState<SprintRunnerScreen> {
  int _index = 0;
  rust_api.QuestionDetailDto? _q;
  final Stopwatch _watch = Stopwatch();
  int? _mcqSelected;
  int _msqMask = 0;
  final TextEditingController _natCtrl = TextEditingController();
  String _confidence = 'SURE';
  bool _showSolution = false;
  rust_api.AttemptVerdictDto? _verdict;
  String? _taggedError;
  String? _error;

  @override
  void initState() {
    super.initState();
    _loadCurrent();
  }

  @override
  void dispose() {
    _watch.stop();
    _natCtrl.dispose();
    super.dispose();
  }

  Future<void> _loadCurrent() async {
    setState(() {
      _q = null;
      _verdict = null;
      _error = null;
      _taggedError = null;
      _showSolution = false;
      _mcqSelected = null;
      _msqMask = 0;
      _natCtrl.clear();
      _confidence = 'SURE';
    });
    if (widget.questionIds.isEmpty) return;
    try {
      final q = await rust_api.getQuestionDetail(
          questionId: widget.questionIds[_index]);
      if (!mounted) return;
      setState(() => _q = q);
      _watch
        ..reset()
        ..start();
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    }
  }

  String _responseJson(String qType) {
    if (_verdict != null) return jsonEncode({'mode': 'skipped'});
    return switch (qType) {
      'MCQ' => jsonEncode({'mode': 'mcq', 'idx': _mcqSelected ?? 0}),
      'MSQ' => jsonEncode({'mode': 'msq', 'mask': _msqMask}),
      'NAT' => jsonEncode({
          'mode': 'nat',
          'value': double.tryParse(_natCtrl.text.trim()) ?? double.nan,
        }),
      _ => jsonEncode({'mode': 'skipped'}),
    };
  }

  Future<void> _submit() async {
    final q = _q;
    if (q == null || _verdict != null) return;
    _watch.stop();
    try {
      final verdict = await rust_api.submitAttempt(
        itemId: q.id,
        responseJson: _responseJson(q.qType),
        confidenceStr: _confidence,
        elapsedMs: BigInt.from(_watch.elapsedMilliseconds),
      );
      if (!mounted) return;
      setState(() => _verdict = verdict);
    } catch (e) {
      if (!mounted) return;
      setState(() => _error = '$e');
    }
  }

  Future<void> _tagError(String tag) async {
    final verdict = _verdict;
    if (verdict == null) return;
    await rust_api.tagAttemptError(attemptId: verdict.attemptId, errorTag: tag);
    if (!mounted) return;
    setState(() => _taggedError = tag);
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
                  // ignore: unused_result
                  ref.read(tabIndexProvider.notifier).state = 0;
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
                : Text('Error: $_error'))
        : Column(
            children: [
              Expanded(
                child: ListView(
                  padding: const EdgeInsets.all(16),
                  children: [
                    Row(
                      mainAxisAlignment: MainAxisAlignment.spaceBetween,
                      children: [
                        Expanded(
                          child: Text(
                              '${q.topicId} · ${q.qType}'
                              '${q.marks != null ? ' · ${q.marks}m' : ''}',
                              style: Theme.of(context).textTheme.titleMedium),
                        ),
                        Chip(label: Text(q.answerSource)),
                      ],
                    ),
                    Text(q.sourceLabel,
                        style: Theme.of(context).textTheme.labelMedium),
                    const Divider(height: 20),
                    AstView(astJson: q.promptAst),
                    if (_verdict == null) ...[
                      const SizedBox(height: 12),
                      if (q.qType == 'MCQ')
                        for (var i = 0; i < 4; i++)
                          RadioListTile<int>(
                            value: i,
                            groupValue: _mcqSelected,
                            title:
                                Text('Option ${String.fromCharCode(65 + i)}'),
                            onChanged: (v) => setState(() => _mcqSelected = v),
                          ),
                      if (q.qType == 'MSQ')
                        for (var i = 0; i < 4; i++)
                          CheckboxListTile(
                            value: ((_msqMask >> i) & 1) == 1,
                            title:
                                Text('Option ${String.fromCharCode(65 + i)}'),
                            onChanged: (_) =>
                                setState(() => _msqMask ^= (1 << i)),
                          ),
                      if (q.qType == 'NAT')
                        TextField(
                          controller: _natCtrl,
                          keyboardType: const TextInputType.numberWithOptions(
                              decimal: true, signed: true),
                          decoration: const InputDecoration(
                            labelText: 'Numerical Answer (NAT)',
                            border: OutlineInputBorder(),
                          ),
                        ),
                    ],
                    if (_verdict != null) ...[
                      const SizedBox(height: 12),
                      Card(
                        color: _verdict!.isCorrect
                            ? Colors.green.withValues(alpha: 0.12)
                            : Colors.red.withValues(alpha: 0.12),
                        child: Padding(
                          padding: const EdgeInsets.all(12),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                _verdict!.isSkipped
                                    ? 'Skipped (0.0 marks)'
                                    : _verdict!.isCorrect
                                        ? 'Correct (+${_verdict!.scoreDelta.toStringAsFixed(2)}) · next in ${_verdict!.nextIntervalDays.toStringAsFixed(1)}d'
                                        : 'Incorrect (${_verdict!.scoreDelta.toStringAsFixed(2)})'
                                            '${_verdict!.falseMastery ? ' · FALSE MASTERY' : ''}',
                                style: const TextStyle(
                                    fontWeight: FontWeight.bold),
                              ),
                              if (!_verdict!.isCorrect) ...[
                                const SizedBox(height: 8),
                                Wrap(
                                  spacing: 6,
                                  children: [
                                    for (final (code, label) in _errorTags)
                                      ChoiceChip(
                                        label: Text(label),
                                        selected: _taggedError == code,
                                        onSelected: (_) => _tagError(code),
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
                          Text('Solution',
                              style: Theme.of(context).textTheme.titleMedium),
                          const Spacer(),
                          TextButton(
                            onPressed: () =>
                                setState(() => _showSolution = !_showSolution),
                            child:
                                Text(_showSolution ? 'Hide' : 'Show solution'),
                          ),
                        ],
                      ),
                      if (_showSolution) AstView(astJson: q.solutionAst),
                    ],
                    if (_error != null)
                      Padding(
                        padding: const EdgeInsets.only(top: 12),
                        child: Text('Error: $_error',
                            style: TextStyle(
                                color: Theme.of(context).colorScheme.error)),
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
                          onSelectionChanged: (s) =>
                              setState(() => _confidence = s.first),
                        ),
                      const SizedBox(height: 8),
                      Row(
                        children: [
                          IconButton(
                            onPressed: _index > 0 ? _previous : null,
                            icon: const Icon(Icons.chevron_left),
                          ),
                          if (_verdict == null) ...[
                            const Spacer(),
                            FilledButton(
                              onPressed: _submit,
                              child: const Text('Submit'),
                            ),
                          ] else ...[
                            const Spacer(),
                            FilledButton.icon(
                              onPressed: _index + 1 < widget.questionIds.length
                                  ? _next
                                  : null,
                              icon: const Icon(Icons.arrow_forward),
                              label: Text(_index + 1 < widget.questionIds.length
                                  ? 'Next'
                                  : 'Done'),
                            ),
                          ],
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
                  '${(_watch.elapsed.inSeconds % 60).toString().padLeft(2, '0')}'),
            ),
          ),
        ],
      ),
      body: questionPane,
    );
  }
}
