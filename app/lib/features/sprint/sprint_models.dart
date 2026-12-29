import '../../bridge/bridge.dart' as rust_api;

/// Recorded in-memory attempt snapshot inside an active Sprint queue.
class SavedAttempt {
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

  const SavedAttempt({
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

  SavedAttempt copyWith({String? taggedError, bool? showSolution}) =>
      SavedAttempt(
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

String formatUserSelection({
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
