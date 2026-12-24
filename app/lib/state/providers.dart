import 'dart:typed_data';

import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../bridge/api.dart' as rust_api;

/// Lightweight seam over generated FRB functions so widget tests can run
/// complete MVRL flows without loading the native Rust library.
abstract interface class GraterBridge {
  Future<String?> getExamDate();
  Future<String> setExamDate({required String examDateIso});
  Future<rust_api.DailyPlanDto> getDailyPlan({required int budgetMins});
  Future<rust_api.QuestionDetailDto> getQuestionDetail({
    required String questionId,
  });
  Future<(String, Uint8List)> getAssetBytes({required String assetId});
  Future<rust_api.AttemptVerdictDto> submitAttempt({
    String? sessionId,
    required String itemId,
    required String responseJson,
    required String confidenceStr,
    required BigInt elapsedMs,
  });
  Future<void> tagAttemptError({
    required String attemptId,
    required String errorTag,
  });
  Future<rust_api.DiagnosticDashboardDto> getDiagnostics({
    required int windowDays,
  });
  Future<List<String>> getTopicQuestionIds({
    required String topicId,
    required int limit,
  });
  Future<List<rust_api.SearchHitDto>> searchOffline({
    required String query,
    required int limit,
  });
  Future<List<rust_api.TopicTitleDto>> getTopicTitles();
}

class RustGraterBridge implements GraterBridge {
  const RustGraterBridge();

  @override
  Future<String?> getExamDate() => rust_api.getExamDate();

  @override
  Future<String> setExamDate({required String examDateIso}) =>
      rust_api.setExamDate(examDateIso: examDateIso);

  @override
  Future<rust_api.DailyPlanDto> getDailyPlan({required int budgetMins}) =>
      rust_api.getDailyPlan(budgetMins: budgetMins);

  @override
  Future<rust_api.QuestionDetailDto> getQuestionDetail({
    required String questionId,
  }) =>
      rust_api.getQuestionDetail(questionId: questionId);

  @override
  Future<(String, Uint8List)> getAssetBytes({required String assetId}) =>
      rust_api.getAssetBytes(assetId: assetId);

  @override
  Future<rust_api.AttemptVerdictDto> submitAttempt({
    String? sessionId,
    required String itemId,
    required String responseJson,
    required String confidenceStr,
    required BigInt elapsedMs,
  }) =>
      rust_api.submitAttempt(
        sessionId: sessionId,
        itemId: itemId,
        responseJson: responseJson,
        confidenceStr: confidenceStr,
        elapsedMs: elapsedMs,
      );

  @override
  Future<void> tagAttemptError({
    required String attemptId,
    required String errorTag,
  }) =>
      rust_api.tagAttemptError(attemptId: attemptId, errorTag: errorTag);

  @override
  Future<rust_api.DiagnosticDashboardDto> getDiagnostics({
    required int windowDays,
  }) =>
      rust_api.getDiagnostics(windowDays: windowDays);

  @override
  Future<List<String>> getTopicQuestionIds({
    required String topicId,
    required int limit,
  }) =>
      rust_api.getTopicQuestionIds(topicId: topicId, limit: limit);

  @override
  Future<List<rust_api.SearchHitDto>> searchOffline({
    required String query,
    required int limit,
  }) =>
      rust_api.searchOffline(query: query, limit: limit);

  @override
  Future<List<rust_api.TopicTitleDto>> getTopicTitles() =>
      rust_api.getTopicTitles();
}

final bridgeProvider =
    Provider<GraterBridge>((ref) => const RustGraterBridge());

/// Source-grounded syllabus titles (content.topics, from syllabus.yaml).
final topicTitlesProvider = FutureProvider.autoDispose<Map<String, String>>(
  (ref) async {
    final rows = await ref.watch(bridgeProvider).getTopicTitles();
    return {for (final row in rows) row.id: row.title};
  },
);

final budgetMinsProvider = StateProvider<int>((ref) => 60);
final diagnosticsWindowProvider = StateProvider<int>((ref) => 14);
final tabIndexProvider = StateProvider<int>((ref) => 0);

/// Question IDs for the active sprint (populated by Today / Analytics / Sprint tab).
final sprintQueueProvider = StateProvider<List<String>>((ref) => <String>[]);

final examDateProvider = FutureProvider.autoDispose<String?>((ref) async {
  return ref.watch(bridgeProvider).getExamDate();
});

final dailyPlanProvider =
    FutureProvider.autoDispose<rust_api.DailyPlanDto>((ref) async {
  final bridge = ref.watch(bridgeProvider);
  final budget = ref.watch(budgetMinsProvider);
  return bridge.getDailyPlan(budgetMins: budget);
});

final diagnosticsProvider =
    FutureProvider.autoDispose<rust_api.DiagnosticDashboardDto>((ref) async {
  final bridge = ref.watch(bridgeProvider);
  final windowDays = ref.watch(diagnosticsWindowProvider);
  return bridge.getDiagnostics(windowDays: windowDays);
});
