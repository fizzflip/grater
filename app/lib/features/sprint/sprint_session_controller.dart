import 'dart:convert';

import '../../bridge/bridge.dart' as rust_api;
import 'sprint_models.dart';

/// Pure session state and timer/load-sequence bookkeeping for SprintRunnerScreen.
class SprintSessionController {
  int _loadSeq = 0;
  String? activeSessionId;
  bool sessionFinished = false;
  final Stopwatch watch = Stopwatch();
  Duration frozenElapsed = Duration.zero;
  bool appResumed = true;
  final Map<String, SavedAttempt> savedAttempts = {};

  int nextLoadSeq() => ++_loadSeq;
  bool isCurrentSeq(int seq) => seq == _loadSeq;
  int get currentLoadSeq => _loadSeq;

  bool isReadOnly(rust_api.QuestionDetailDto q) =>
      !q.gradeable || q.deprecated2027;

  void resetForNewQueue() {
    savedAttempts.clear();
    activeSessionId = null;
    sessionFinished = false;
  }

  void onExternalSessionCleared(String? sessionId) {
    if (sessionId == activeSessionId) {
      sessionFinished = true;
      activeSessionId = null;
    }
  }

  void startTimer({required bool isActive}) {
    watch.stop();
    watch.reset();
    frozenElapsed = Duration.zero;
    if (isActive && appResumed) {
      watch.start();
    }
  }

  void resumeTimer({
    required bool isActive,
    required bool hasEditableQuestion,
  }) {
    if (!watch.isRunning && isActive && appResumed && hasEditableQuestion) {
      watch.start();
    }
  }

  void stopTimer() => watch.stop();

  double? parseNat(String raw) {
    final trimmed = raw.trim();
    if (trimmed.isEmpty) return null;
    final v = double.tryParse(trimmed);
    if (v == null || !v.isFinite) return null;
    return v;
  }

  bool canSubmit(
    rust_api.QuestionDetailDto q, {
    required int? mcqSelected,
    required int msqMask,
    required String natText,
  }) {
    if (isReadOnly(q)) return false;
    return switch (q.qType) {
      'MCQ' => mcqSelected != null,
      'MSQ' => msqMask != 0,
      'NAT' => parseNat(natText) != null,
      _ => false,
    };
  }

  String? buildResponseJson(
    String qType, {
    required int? mcqSelected,
    required int msqMask,
    required String natText,
  }) {
    return switch (qType) {
      'MCQ' =>
        mcqSelected == null
            ? null
            : jsonEncode({'mode': 'mcq', 'idx': mcqSelected}),
      'MSQ' =>
        msqMask == 0 ? null : jsonEncode({'mode': 'msq', 'mask': msqMask}),
      'NAT' => () {
        final v = parseNat(natText);
        return v == null ? null : jsonEncode({'mode': 'nat', 'value': v});
      }(),
      _ => null,
    };
  }

  void updateTaggedError(String itemId, String tag) {
    final prev = savedAttempts[itemId];
    if (prev != null) {
      savedAttempts[itemId] = prev.copyWith(taggedError: tag);
    }
  }

  void updateShowSolution(String itemId, bool show) {
    final prev = savedAttempts[itemId];
    if (prev != null) {
      savedAttempts[itemId] = prev.copyWith(showSolution: show);
    }
  }

  List<SavedAttempt> orderedSavedAttempts(List<String> questionIds) => [
    for (final id in questionIds)
      if (savedAttempts.containsKey(id)) savedAttempts[id]!,
  ];

  int get totalSavedElapsedMs => savedAttempts.values.fold<int>(
    0,
    (sum, a) => sum + a.elapsed.inMilliseconds,
  );
}
