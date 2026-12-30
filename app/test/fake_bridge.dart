import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:typed_data';

import 'package:grater/bridge/bridge.dart' as rust_api;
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
  List<rust_api.TopicProgressDto> syllabusProgress;
  List<rust_api.DiagnosticCheckpointDto> checkpoints;
  Map<String, List<rust_api.ConceptCardDto>> topicCards;
  Map<String, List<rust_api.SearchHitDto>> similarQuestions;
  Map<String, List<rust_api.TopicQuestionRowDto>> topicQuestions;
  Map<String, rust_api.QuestionAnnotationDto> annotations;
  Set<String> dueItemIds;
  List<String> checkpointDrillIds;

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
    List<rust_api.TopicProgressDto>? syllabusProgress,
    List<rust_api.DiagnosticCheckpointDto>? checkpoints,
    Map<String, List<rust_api.ConceptCardDto>>? topicCards,
    Map<String, List<rust_api.SearchHitDto>>? similarQuestions,
    Map<String, List<rust_api.TopicQuestionRowDto>>? topicQuestions,
    Map<String, rust_api.QuestionAnnotationDto>? annotations,
    Set<String>? dueItemIds,
    List<String>? checkpointDrillIds,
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
           ],
       syllabusProgress = syllabusProgress ?? const [],
       checkpoints = checkpoints ?? [],
       topicCards = topicCards ?? const {},
       similarQuestions = similarQuestions ?? const {},
       topicQuestions = topicQuestions ?? const {},
       annotations = annotations ?? {},
       dueItemIds = dueItemIds ?? {},
       checkpointDrillIds = checkpointDrillIds ?? const [];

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
    bool dueOnly = false,
    String? topicId,
    required int limit,
  }) async {
    final nowMs = DateTime.now().millisecondsSinceEpoch;
    final cutoffMs = nowMs - windowDays * 86400000;
    final sorted = [...mistakes]
      ..sort((a, b) {
        final cmp = b.attemptedAtMs.compareTo(a.attemptedAtMs);
        return cmp != 0 ? cmp : b.attemptId.compareTo(a.attemptId);
      });
    final seenItems = <String>{};
    final out = <rust_api.MistakeRowDto>[];
    for (final m in sorted) {
      if (topicId != null && m.topicId != topicId) continue;
      if (dueOnly) {
        if (!seenItems.add(m.itemId)) continue;
        if (!dueItemIds.contains(m.itemId)) continue;
      } else if (m.attemptedAtMs < cutoffMs) {
        continue;
      }
      if (errorTag != null && m.errorTag != errorTag) continue;
      out.add(m);
      if (out.length >= limit) break;
    }
    return out;
  }

  @override
  Future<List<rust_api.SearchHitDto>> getSimilarQuestions({
    required String questionId,
    required int limit,
  }) async => (similarQuestions[questionId] ?? const []).take(limit).toList();

  @override
  Future<rust_api.DiagnosticCheckpointDto> saveCheckpoint({
    required String label,
  }) async {
    final trimmed = label.trim();
    final baseLabel = trimmed.isEmpty
        ? 'Checkpoint'
        : String.fromCharCodes(trimmed.runes.take(64));
    final hasBaseline = checkpoints.any((c) => c.isBaseline);
    final isBaseline = !hasBaseline && submissions.length >= 10;
    final cp = rust_api.DiagnosticCheckpointDto(
      checkpointId: 'cp-${checkpoints.length + 1}',
      label: baseLabel,
      isBaseline: isBaseline,
      createdAtMs: DateTime.now().millisecondsSinceEpoch,
      attemptsN: submissions.length,
      totalBleed: 1.5,
      accuracyPct: 60.0,
      falseMasteryHits: 1,
      meanRecallPct: 45.0,
      topicsMastered: 2,
      topicsTotal: 54,
      recommendedDetox: rust_api.DetoxPrescriptionDto.speedLadder,
      subjects: const [],
    );
    checkpoints = [cp, ...checkpoints];
    return cp;
  }

  @override
  Future<List<rust_api.DiagnosticCheckpointDto>> getCheckpoints() async =>
      List.of(checkpoints);

  @override
  Future<List<rust_api.TopicProgressDto>> getSyllabusProgress() async =>
      List.of(syllabusProgress);

  @override
  Future<List<rust_api.TopicQuestionRowDto>> getTopicQuestions({
    required String topicId,
    int? yearMin,
    int? yearMax,
    required bool gradeableOnly,
    required int limit,
  }) async {
    final cap = limit.clamp(1, 500);
    final rows =
        (topicQuestions[topicId] ?? const [])
            .where(
              (q) =>
                  (yearMin == null || (q.year ?? 0) >= yearMin) &&
                  (yearMax == null || (q.year ?? 9999) <= yearMax) &&
                  (!gradeableOnly || (q.gradeable && !q.deprecated2027)),
            )
            .map((q) {
              final ann = annotations[q.id];
              if (ann == null) return q;
              return rust_api.TopicQuestionRowDto(
                id: q.id,
                qType: q.qType,
                marks: q.marks,
                year: q.year,
                sourceLabel: q.sourceLabel,
                searchTitle: q.searchTitle,
                gradeable: q.gradeable,
                deprecated2027: q.deprecated2027,
                repeatOf: q.repeatOf,
                attempted: q.attempted,
                lastCorrect: q.lastCorrect,
                isDue: q.isDue,
                isBookmarked: ann.isBookmarked,
                hasNote: ann.noteText.isNotEmpty,
              );
            })
            .toList()
          ..sort((a, b) {
            final ay = a.year;
            final by = b.year;
            if (ay == null && by != null) return 1;
            if (ay != null && by == null) return -1;
            if (ay != null && by != null && ay != by) return by.compareTo(ay);
            return a.id.compareTo(b.id);
          });
    return rows.take(cap).toList();
  }

  @override
  Future<List<String>> getCheckpointDrillIds({required int limit}) async =>
      checkpointDrillIds.take(limit).toList();

  @override
  Future<void> setQuestionBookmark({
    required String itemId,
    required bool bookmarked,
  }) async {
    if (!questions.containsKey(itemId)) {
      throw StateError('question not found: $itemId');
    }
    final prev = annotations[itemId];
    annotations[itemId] = rust_api.QuestionAnnotationDto(
      itemId: itemId,
      isBookmarked: bookmarked,
      noteText: prev?.noteText ?? '',
      updatedAtMs: DateTime.now().millisecondsSinceEpoch,
    );
  }

  @override
  Future<void> setQuestionNote({
    required String itemId,
    required String noteText,
  }) async {
    final cleaned = noteText.trim();
    if (cleaned.runes.length > 500) {
      throw ArgumentError('note exceeds 500 characters');
    }
    if (!questions.containsKey(itemId)) {
      throw StateError('question not found: $itemId');
    }
    final prev = annotations[itemId];
    annotations[itemId] = rust_api.QuestionAnnotationDto(
      itemId: itemId,
      isBookmarked: prev?.isBookmarked ?? false,
      noteText: cleaned,
      updatedAtMs: DateTime.now().millisecondsSinceEpoch,
    );
  }

  @override
  Future<rust_api.QuestionAnnotationDto> getQuestionAnnotation({
    required String itemId,
  }) async =>
      annotations[itemId] ??
      rust_api.QuestionAnnotationDto(
        itemId: itemId,
        isBookmarked: false,
        noteText: '',
        updatedAtMs: 0,
      );

  @override
  Future<List<rust_api.SavedQuestionRowDto>> getSavedQuestions({
    String? topicId,
    required int limit,
  }) async {
    final cap = limit.clamp(1, 500);
    final out = <rust_api.SavedQuestionRowDto>[];
    for (final entry in annotations.entries) {
      final a = entry.value;
      if (!a.isBookmarked && a.noteText.isEmpty) continue;
      final q = questions[a.itemId];
      if (topicId != null && q?.topicId != topicId) continue;
      out.add(
        rust_api.SavedQuestionRowDto(
          itemId: a.itemId,
          topicId: q?.topicId ?? '',
          topicTitle: q?.topicId ?? '',
          sourceLabel: q?.sourceLabel ?? a.itemId,
          qType: q?.qType ?? 'MCQ',
          isBookmarked: a.isBookmarked,
          noteText: a.noteText,
          updatedAtMs: a.updatedAtMs,
        ),
      );
    }
    out.sort((a, b) {
      final cmp = b.updatedAtMs.compareTo(a.updatedAtMs);
      return cmp != 0 ? cmp : a.itemId.compareTo(b.itemId);
    });
    return out.take(cap).toList();
  }

  @override
  Future<List<rust_api.ConceptCardDto>> getTopicCards({
    required String topicId,
  }) async => List.of(topicCards[topicId] ?? const []);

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
      jsonEncode({'version': 4, 'sync_events': <Object>[], 'prefs': userPrefs});

  @override
  Future<void> exportUserDataToFile({required String destPath}) async {
    final json = await exportUserData();
    File(destPath).writeAsStringSync(json, flush: true);
  }

  @override
  Future<rust_api.ImportSummaryDto> importUserData({
    required String backupJson,
    required bool replaceExisting,
  }) async {
    final decoded = jsonDecode(backupJson) as Map<String, dynamic>;
    final ver = decoded['version'];
    if (ver != 4) {
      throw StateError('unsupported backup version $ver');
    }
    final events = decoded['sync_events'] as List<dynamic>? ?? const [];
    final prefs = decoded['prefs'];
    if (prefs is Map) {
      if (replaceExisting) {
        userPrefs = {for (final e in prefs.entries) '${e.key}': '${e.value}'};
      } else {
        userPrefs = {
          ...userPrefs,
          for (final e in prefs.entries) '${e.key}': '${e.value}',
        };
      }
    }
    return rust_api.ImportSummaryDto(
      importedEvents: events.length,
      skippedDuplicates: 0,
      totalEvents: events.length,
      replacedExisting: replaceExisting,
    );
  }

  @override
  Future<rust_api.ImportSummaryDto> importUserDataFromFile({
    required String sourcePath,
    required bool replaceExisting,
  }) async {
    final raw = File(sourcePath).readAsStringSync();
    return importUserData(backupJson: raw, replaceExisting: replaceExisting);
  }

  @override
  Future<void> resetProgress() async {
    userPrefs = Map.of(userPrefs)
      ..removeWhere((k, _) => k != 'onboarding_done' && k != 'exam_date_iso');
    annotations = {};
    checkpoints = [];
    dueItemIds = {};
    mistakes = const [];
    sprintHistory = const [];
    submissions.clear();
    tags.clear();
    syllabusProgress = const [];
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
