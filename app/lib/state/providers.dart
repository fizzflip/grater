import 'dart:typed_data';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../bridge/api.dart' as rust_api;
import '../platform/platform_services.dart';
import '../render/ast_renderer.dart';

/// Lightweight seam over generated FRB functions so widget tests can run
/// complete MVRL flows without loading the native Rust library.
abstract interface class GraterBridge {
  Future<String?> getExamDate();
  Future<String> setExamDate({required String examDateIso});
  Future<rust_api.DailyPlanDto> getDailyPlan({required int budgetMins});
  Future<rust_api.QuestionDetailDto> getQuestionDetail({
    required String questionId,
  });
  Future<String?> getQuestionAnswer({required String questionId});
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
  Future<List<rust_api.MistakeRowDto>> getMistakes({
    required int windowDays,
    String? errorTag,
    required int limit,
  });
  Future<List<rust_api.SprintHistoryRowDto>> getSprintHistory({
    required int limit,
  });
  Future<List<rust_api.UserPrefDto>> getUserPrefs();
  Future<void> setUserPref({required String key, required String valJson});
  Future<String> exportUserData();
  Future<void> resetProgress();
  Future<String> startSprintSession({required String mode});
  Future<void> finishSprintSession({required String sessionId});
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
  }) => rust_api.getQuestionDetail(questionId: questionId);

  @override
  Future<String?> getQuestionAnswer({required String questionId}) =>
      rust_api.getQuestionAnswer(questionId: questionId);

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
  }) => rust_api.submitAttempt(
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
  }) => rust_api.tagAttemptError(attemptId: attemptId, errorTag: errorTag);

  @override
  Future<rust_api.DiagnosticDashboardDto> getDiagnostics({
    required int windowDays,
  }) => rust_api.getDiagnostics(windowDays: windowDays);

  @override
  Future<List<String>> getTopicQuestionIds({
    required String topicId,
    required int limit,
  }) => rust_api.getTopicQuestionIds(topicId: topicId, limit: limit);

  @override
  Future<List<rust_api.SearchHitDto>> searchOffline({
    required String query,
    required int limit,
  }) => rust_api.searchOffline(query: query, limit: limit);

  @override
  Future<List<rust_api.TopicTitleDto>> getTopicTitles() =>
      rust_api.getTopicTitles();

  @override
  Future<List<rust_api.MistakeRowDto>> getMistakes({
    required int windowDays,
    String? errorTag,
    required int limit,
  }) => rust_api.getMistakes(
    windowDays: windowDays,
    errorTag: errorTag,
    limit: limit,
  );

  @override
  Future<List<rust_api.SprintHistoryRowDto>> getSprintHistory({
    required int limit,
  }) => rust_api.getSprintHistory(limit: limit);

  @override
  Future<List<rust_api.UserPrefDto>> getUserPrefs() => rust_api.getUserPrefs();

  @override
  Future<void> setUserPref({required String key, required String valJson}) =>
      rust_api.setUserPref(key: key, valJson: valJson);

  @override
  Future<String> exportUserData() => rust_api.exportUserData();

  @override
  Future<void> resetProgress() => rust_api.resetProgress();

  @override
  Future<String> startSprintSession({required String mode}) =>
      rust_api.startSprintSession(mode: mode);

  @override
  Future<void> finishSprintSession({required String sessionId}) =>
      rust_api.finishSprintSession(sessionId: sessionId);
}

final bridgeProvider = Provider<GraterBridge>(
  (ref) => const RustGraterBridge(),
);

final platformServicesProvider = Provider<PlatformServices>(
  (ref) => createDefaultPlatformServices(),
);

/// Scoped LRU cache for decoded crop assets, tied to the active bridge instance.
final astAssetCacheProvider = Provider<AstAssetCache>((ref) {
  ref.watch(bridgeProvider);
  final cache = AstAssetCache();
  ref.onDispose(cache.clear);
  return cache;
});

/// Source-grounded syllabus titles (content.topics, from syllabus.yaml).
final topicTitlesProvider = FutureProvider<Map<String, String>>((ref) async {
  final rows = await ref.watch(bridgeProvider).getTopicTitles();
  return {for (final row in rows) row.id: row.title};
});

class IntSettingNotifier extends Notifier<int> {
  final int initial;
  IntSettingNotifier(this.initial);

  @override
  int build() => initial;

  void set(int value) => state = value;
}

class SprintQueueNotifier extends Notifier<List<String>> {
  @override
  List<String> build() => const <String>[];

  void set(List<String> ids) => state = ids;
}

final budgetMinsProvider = NotifierProvider<IntSettingNotifier, int>(
  () => IntSettingNotifier(60),
);
final diagnosticsWindowProvider = NotifierProvider<IntSettingNotifier, int>(
  () => IntSettingNotifier(14),
);
final tabIndexProvider = NotifierProvider<IntSettingNotifier, int>(
  () => IntSettingNotifier(0),
);
final sprintStartIndexProvider = NotifierProvider<IntSettingNotifier, int>(
  () => IntSettingNotifier(0),
);
final sprintOriginTabProvider = NotifierProvider<IntSettingNotifier, int>(
  () => IntSettingNotifier(0),
);
final sprintSessionModeProvider =
    NotifierProvider<StringSettingNotifier, String?>(
      () => StringSettingNotifier('DAILY_SPRINT'),
    );

/// Active unfinalized `mock_sessions` ID once a sprint has recorded >= 1 attempt.
final activeSprintSessionIdProvider =
    NotifierProvider<StringSettingNotifier, String?>(
      () => StringSettingNotifier(null),
    );

/// Question IDs for the active sprint (populated by Today / Search / Analytics).
final sprintQueueProvider = NotifierProvider<SprintQueueNotifier, List<String>>(
  SprintQueueNotifier.new,
);

final examDateProvider = FutureProvider.autoDispose<String?>((ref) async {
  return ref.watch(bridgeProvider).getExamDate();
});

final dailyPlanProvider = FutureProvider.autoDispose<rust_api.DailyPlanDto>((
  ref,
) async {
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

/// Local user preferences persisted through `user_prefs` (deterministic event log).
final userPrefsProvider = FutureProvider<Map<String, String>>((ref) async {
  final rows = await ref.watch(bridgeProvider).getUserPrefs();
  return {for (final row in rows) row.key: row.valJson};
});

final mistakesProvider =
    FutureProvider.autoDispose<List<rust_api.MistakeRowDto>>((ref) async {
      final bridge = ref.watch(bridgeProvider);
      final window = ref.watch(diagnosticsWindowProvider);
      final tag = ref.watch(mistakeTagFilterProvider);
      return bridge.getMistakes(windowDays: window, errorTag: tag, limit: 100);
    });

final sprintHistoryProvider =
    FutureProvider.autoDispose<List<rust_api.SprintHistoryRowDto>>((ref) async {
      return ref.watch(bridgeProvider).getSprintHistory(limit: 50);
    });

class StringSettingNotifier extends Notifier<String?> {
  final String? initial;
  StringSettingNotifier(this.initial);

  @override
  String? build() => initial;

  void set(String? value) => state = value;
}

class BoolSettingNotifier extends Notifier<bool> {
  final bool initial;
  BoolSettingNotifier([this.initial = false]);

  @override
  bool build() => initial;

  void set(bool value) => state = value;
}

final mistakeTagFilterProvider =
    NotifierProvider<StringSettingNotifier, String?>(
      () => StringSettingNotifier(null),
    );
final showStopwatchProvider = NotifierProvider<BoolSettingNotifier, bool>(
  () => BoolSettingNotifier(true),
);
final hapticsEnabledProvider = NotifierProvider<BoolSettingNotifier, bool>(
  () => BoolSettingNotifier(true),
);
final soundEnabledProvider = NotifierProvider<BoolSettingNotifier, bool>(
  () => BoolSettingNotifier(false),
);

class ThemeModeNotifier extends Notifier<ThemeMode> {
  final ThemeMode initial;
  ThemeModeNotifier([this.initial = ThemeMode.system]);
  @override
  ThemeMode build() => initial;
  void set(ThemeMode mode) => state = mode;
}

final themeModeProvider = NotifierProvider<ThemeModeNotifier, ThemeMode>(
  ThemeModeNotifier.new,
);
