import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:grater/bridge/api.dart' as rust_api;
import 'package:grater/state/providers.dart';

/// Standard valid 1x1 transparent PNG for headless `Image.memory` widget tests.
final Uint8List kTestPngBytes = Uint8List.fromList([
  0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, //
  0x49, 0x48, 0x44, 0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01,
  0x08, 0x06, 0x00, 0x00, 0x00, 0x1F, 0x15, 0xC4, 0x89, 0x00, 0x00, 0x00,
  0x0A, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00, 0x01, 0x00, 0x00,
  0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
  0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
]);

class FakeGraterBridge implements GraterBridge {
  String? examDate;
  rust_api.DailyPlanDto dailyPlan;
  rust_api.DiagnosticDashboardDto dashboard;
  Map<String, rust_api.QuestionDetailDto> questions;
  Map<String, String?> answers;
  Map<String, List<String>> topicQuestionIds;
  Map<String, Uint8List> assets;
  List<rust_api.MistakeRowDto> mistakes;
  List<rust_api.SprintHistoryRowDto> sprintHistory;
  Map<String, String> userPrefs;
  final List<String> startedSessions = [];
  final List<String> finishedSessions = [];
  List<rust_api.TopicTitleDto> topicTitles;

  Future<rust_api.QuestionDetailDto> Function(String questionId)? onGetDetail;
  Future<String?> Function(String questionId)? onGetAnswer;
  int getQuestionAnswerCalls = 0;
  Future<rust_api.AttemptVerdictDto> Function(
    String itemId,
    String responseJson,
    String confidenceStr,
  )?
  onSubmit;
  Future<void> Function(String attemptId, String errorTag)? onTagError;
  Future<rust_api.DiagnosticDashboardDto> Function(int windowDays)?
  onGetDiagnostics;
  Future<List<rust_api.SearchHitDto>> Function(String query, int limit)?
  onSearch;

  int getDailyPlanCalls = 0;
  int? lastBudgetMins;
  int getDiagnosticsCalls = 0;
  int? lastWindowDays;
  final List<(String itemId, String responseJson, String confidence)>
  submissions = [];
  final List<(String attemptId, String tag)> tags = [];

  FakeGraterBridge({
    this.examDate,
    rust_api.DailyPlanDto? dailyPlan,
    rust_api.DiagnosticDashboardDto? dashboard,
    Map<String, rust_api.QuestionDetailDto>? questions,
    Map<String, String?>? answers,
    Map<String, List<String>>? topicQuestionIds,
    Map<String, Uint8List>? assets,
    List<rust_api.TopicTitleDto>? topicTitles,
    List<rust_api.MistakeRowDto>? mistakes,
    List<rust_api.SprintHistoryRowDto>? sprintHistory,
    Map<String, String>? userPrefs,
  }) : dailyPlan =
           dailyPlan ??
           const rust_api.DailyPlanDto(
             daysToExam: 45,
             targetRetention: 0.90,
             budgetMins: 60,
             totalEstMins: 10,
             items: [],
           ),
       dashboard =
           dashboard ??
           const rust_api.DiagnosticDashboardDto(
             bleed: [],
             quadrants: [],
             calibration: [],
             topRoi: [],
             recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
             detoxReason: 'No acute bleed.',
             mistakesCount: 0,
             sprintsCount: 0,
           ),
       questions = questions ?? {},
       answers = answers ?? {},
       topicQuestionIds = topicQuestionIds ?? {},
       assets = assets ?? {},
       mistakes = mistakes ?? const [],
       sprintHistory = sprintHistory ?? const [],
       userPrefs = userPrefs ?? {},
       topicTitles =
           topicTitles ??
           const [
             rust_api.TopicTitleDto(id: 'ga.verbal', title: 'Verbal Aptitude'),
           ];

  @override
  Future<String?> getExamDate() async => examDate;

  @override
  Future<String> setExamDate({required String examDateIso}) async {
    examDate = examDateIso;
    return examDateIso;
  }

  @override
  Future<rust_api.DailyPlanDto> getDailyPlan({required int budgetMins}) async {
    getDailyPlanCalls++;
    lastBudgetMins = budgetMins;
    return dailyPlan;
  }

  @override
  Future<rust_api.QuestionDetailDto> getQuestionDetail({
    required String questionId,
  }) async {
    if (onGetDetail != null) return onGetDetail!(questionId);
    final q = questions[questionId];
    if (q == null) throw StateError('question not found: $questionId');
    return q;
  }

  @override
  Future<String?> getQuestionAnswer({required String questionId}) async {
    getQuestionAnswerCalls++;
    if (onGetAnswer != null) return onGetAnswer!(questionId);
    return answers[questionId];
  }

  @override
  Future<Uint8List> getAssetBytes({required String assetId}) async {
    final hit = assets[assetId];
    if (hit == null) throw StateError('asset not found: $assetId');
    return hit;
  }

  @override
  Future<rust_api.AttemptVerdictDto> submitAttempt({
    String? sessionId,
    required String itemId,
    required String responseJson,
    required String confidenceStr,
    required BigInt elapsedMs,
  }) async {
    submissions.add((itemId, responseJson, confidenceStr));
    if (onSubmit != null) {
      return onSubmit!(itemId, responseJson, confidenceStr);
    }
    final isSkipped = responseJson.contains('"skipped"');
    return rust_api.AttemptVerdictDto(
      attemptId: 'att-${submissions.length}',
      isCorrect: false,
      isSkipped: isSkipped,
      scoreDelta: isSkipped ? 0.0 : -0.6667,
      fsrsRating: 1,
      falseMastery: !isSkipped && confidenceStr == 'SURE',
      nextIntervalDays: 1.0,
      nextDueMs: 1766100000000,
      correctAnswerDisplay: 'Option B',
    );
  }

  @override
  Future<void> tagAttemptError({
    required String attemptId,
    required String errorTag,
  }) async {
    if (onTagError != null) return onTagError!(attemptId, errorTag);
    tags.add((attemptId, errorTag));
  }

  @override
  Future<rust_api.DiagnosticDashboardDto> getDiagnostics({
    required int windowDays,
  }) async {
    getDiagnosticsCalls++;
    lastWindowDays = windowDays;
    if (onGetDiagnostics != null) return onGetDiagnostics!(windowDays);
    return dashboard;
  }

  @override
  Future<List<String>> getTopicQuestionIds({
    required String topicId,
    required int limit,
  }) async => (topicQuestionIds[topicId] ?? const []).take(limit).toList();

  @override
  Future<List<rust_api.TopicTitleDto>> getTopicTitles() async => topicTitles;

  @override
  Future<List<rust_api.SearchHitDto>> searchOffline({
    required String query,
    required int limit,
  }) async {
    if (onSearch != null) return onSearch!(query, limit);
    return const [];
  }

  @override
  Future<List<rust_api.MistakeRowDto>> getMistakes({
    required int windowDays,
    String? errorTag,
    required int limit,
  }) async => mistakes
      .where((m) => errorTag == null || m.errorTag == errorTag)
      .toList();

  @override
  Future<List<rust_api.SprintHistoryRowDto>> getSprintHistory({
    required int limit,
  }) async => sprintHistory;

  @override
  Future<List<rust_api.UserPrefDto>> getUserPrefs() async => userPrefs.entries
      .map((e) => rust_api.UserPrefDto(key: e.key, valJson: e.value))
      .toList();

  @override
  Future<void> setUserPref({
    required String key,
    required String valJson,
  }) async {
    userPrefs[key] = valJson;
  }

  @override
  Future<String> exportUserData() async =>
      '{"version":1,"prefs":${jsonEncode(userPrefs)}}';

  @override
  Future<void> resetProgress() async {
    userPrefs.removeWhere((k, _) => k != 'onboarding_done');
  }

  @override
  Future<String> startSprintSession({required String mode}) async {
    final id = 'sess-${startedSessions.length + 1}';
    startedSessions.add('$mode:$id');
    return id;
  }

  @override
  Future<void> finishSprintSession({required String sessionId}) async {
    finishedSessions.add(sessionId);
  }
}
