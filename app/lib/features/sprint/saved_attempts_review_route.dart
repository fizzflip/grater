import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';

import '../../bridge/api.dart' as rust_api;
import '../../render/ast_renderer.dart';
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import 'answer_review_screen.dart';
import 'sprint_models.dart';

/// Multi-item Prev/Next review flow launched from `SprintSummarySheet`.
class SavedAttemptsReviewRoute extends StatefulWidget {
  final List<SavedAttempt> attempts;
  final int initialIndex;
  final List<String> questionIds;
  final GraterBridge bridge;
  final AstAssetCache assetCache;
  final Future<void> Function(String itemId, String attemptId, String tag)
  onTag;

  const SavedAttemptsReviewRoute({
    super.key,
    required this.attempts,
    required this.initialIndex,
    required this.questionIds,
    required this.bridge,
    required this.assetCache,
    required this.onTag,
  });

  @override
  State<SavedAttemptsReviewRoute> createState() =>
      _SavedAttemptsReviewRouteState();
}

class _SavedAttemptsReviewRouteState extends State<SavedAttemptsReviewRoute> {
  late int _pos = widget.initialIndex.clamp(0, widget.attempts.length - 1);
  late final List<SavedAttempt> _attempts = List.of(widget.attempts);
  final Map<String, rust_api.QuestionDetailDto> _details = {};
  int _loadSeq = 0;
  String? _error;

  Future<Uint8List> _assetLoader(String id) =>
      widget.bridge.getAssetBytes(assetId: id);

  @override
  void initState() {
    super.initState();
    _loadCurrent();
  }

  Future<void> _loadCurrent() async {
    final attempt = _attempts[_pos];
    if (_details.containsKey(attempt.itemId)) return;
    final seq = ++_loadSeq;
    setState(() => _error = null);
    try {
      final q = await widget.bridge.getQuestionDetail(
        questionId: attempt.itemId,
      );
      if (!mounted || seq != _loadSeq) return;
      setState(() => _details[attempt.itemId] = q);
    } catch (e) {
      if (!mounted || seq != _loadSeq) return;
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
    final userLabel = formatUserSelection(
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
      assetLoader: _assetLoader,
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
