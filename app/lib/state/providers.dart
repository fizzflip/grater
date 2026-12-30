import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../bridge/bridge.dart' as rust_api;
import '../core/app_constants.dart';
import '../platform/platform_services.dart';
import '../render/ast_model.dart';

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
  Future<Uint8List> getAssetBytes({required String assetId});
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
    bool dueOnly = false,
    String? topicId,
    required int limit,
  });
  Future<List<rust_api.SearchHitDto>> getSimilarQuestions({
    required String questionId,
    required int limit,
  });
  Future<rust_api.DiagnosticCheckpointDto> saveCheckpoint({
    required String label,
  });
  Future<List<rust_api.DiagnosticCheckpointDto>> getCheckpoints();
  Future<List<rust_api.TopicProgressDto>> getSyllabusProgress();
  Future<List<rust_api.TopicQuestionRowDto>> getTopicQuestions({
    required String topicId,
    int? yearMin,
    int? yearMax,
    required bool gradeableOnly,
    required int limit,
  });
  Future<List<String>> getCheckpointDrillIds({required int limit});
  Future<void> setQuestionBookmark({
    required String itemId,
    required bool bookmarked,
  });
  Future<void> setQuestionNote({
    required String itemId,
    required String noteText,
  });
  Future<rust_api.QuestionAnnotationDto> getQuestionAnnotation({
    required String itemId,
  });
  Future<List<rust_api.SavedQuestionRowDto>> getSavedQuestions({
    String? topicId,
    required int limit,
  });
  Future<List<rust_api.ConceptCardDto>> getTopicCards({
    required String topicId,
  });
  Future<List<rust_api.SprintHistoryRowDto>> getSprintHistory({
    required int limit,
  });
  Future<List<rust_api.UserPrefDto>> getUserPrefs();
  Future<void> setUserPref({required String key, required String valJson});
  Future<String> exportUserData();
  Future<void> exportUserDataToFile({required String destPath});
  Future<rust_api.ImportSummaryDto> importUserData({
    required String backupJson,
    required bool replaceExisting,
  });
  Future<rust_api.ImportSummaryDto> importUserDataFromFile({
    required String sourcePath,
    required bool replaceExisting,
  });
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
  Future<Uint8List> getAssetBytes({required String assetId}) =>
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
    bool dueOnly = false,
    String? topicId,
    required int limit,
  }) => rust_api.getMistakes(
    windowDays: windowDays,
    errorTag: errorTag,
    dueOnly: dueOnly,
    topicId: topicId,
    limit: limit,
  );

  @override
  Future<List<rust_api.SearchHitDto>> getSimilarQuestions({
    required String questionId,
    required int limit,
  }) => rust_api.getSimilarQuestions(questionId: questionId, limit: limit);

  @override
  Future<rust_api.DiagnosticCheckpointDto> saveCheckpoint({
    required String label,
  }) => rust_api.saveCheckpoint(label: label);

  @override
  Future<List<rust_api.DiagnosticCheckpointDto>> getCheckpoints() =>
      rust_api.getCheckpoints();

  @override
  Future<List<rust_api.TopicProgressDto>> getSyllabusProgress() =>
      rust_api.getSyllabusProgress();

  @override
  Future<List<rust_api.TopicQuestionRowDto>> getTopicQuestions({
    required String topicId,
    int? yearMin,
    int? yearMax,
    required bool gradeableOnly,
    required int limit,
  }) => rust_api.getTopicQuestions(
    topicId: topicId,
    yearMin: yearMin,
    yearMax: yearMax,
    gradeableOnly: gradeableOnly,
    limit: limit,
  );

  @override
  Future<List<String>> getCheckpointDrillIds({required int limit}) =>
      rust_api.getCheckpointDrillIds(limit: limit);

  @override
  Future<void> setQuestionBookmark({
    required String itemId,
    required bool bookmarked,
  }) => rust_api.setQuestionBookmark(itemId: itemId, bookmarked: bookmarked);

  @override
  Future<void> setQuestionNote({
    required String itemId,
    required String noteText,
  }) => rust_api.setQuestionNote(itemId: itemId, noteText: noteText);

  @override
  Future<rust_api.QuestionAnnotationDto> getQuestionAnnotation({
    required String itemId,
  }) => rust_api.getQuestionAnnotation(itemId: itemId);

  @override
  Future<List<rust_api.SavedQuestionRowDto>> getSavedQuestions({
    String? topicId,
    required int limit,
  }) => rust_api.getSavedQuestions(topicId: topicId, limit: limit);

  @override
  Future<List<rust_api.ConceptCardDto>> getTopicCards({
    required String topicId,
  }) => rust_api.getTopicCards(topicId: topicId);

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
  Future<void> exportUserDataToFile({required String destPath}) =>
      rust_api.exportUserDataToFile(destPath: destPath);

  @override
  Future<rust_api.ImportSummaryDto> importUserData({
    required String backupJson,
    required bool replaceExisting,
  }) => rust_api.importUserData(
    backupJson: backupJson,
    replaceExisting: replaceExisting,
  );

  @override
  Future<rust_api.ImportSummaryDto> importUserDataFromFile({
    required String sourcePath,
    required bool replaceExisting,
  }) => rust_api.importUserDataFromFile(
    srcPath: sourcePath,
    replaceExisting: replaceExisting,
  );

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

/// Cached asset loader closure bound to the active bridge (avoids per-build allocations).
final astAssetLoaderProvider = Provider<AstAssetLoader>((ref) {
  final bridge = ref.watch(bridgeProvider);
  return (id) => bridge.getAssetBytes(assetId: id);
});

/// Tracks tabs whose backing SQLite data changed while hidden (e.g. during an
/// active Sprint) so hidden `Today` / `Progress` trees never recompute mid-sprint.
class DirtyTabsNotifier extends Notifier<Set<int>> {
  @override
  Set<int> build() => const <int>{};

  void mark(int tab) {
    if (!state.contains(tab)) state = {...state, tab};
  }

  bool consume(int tab) {
    if (!state.contains(tab)) return false;
    state = {...state}..remove(tab);
    return true;
  }

  void clear() {
    if (state.isNotEmpty) state = const <int>{};
  }
}

final dirtyTabsProvider = NotifierProvider<DirtyTabsNotifier, Set<int>>(
  DirtyTabsNotifier.new,
);

/// Invalidates all backing providers for a top-level tab on a [ProviderContainer]
/// so async flows remain safe even if their originating widget unmounts.
void invalidateTabDataForContainer(ProviderContainer container, int tab) {
  if (tab == 0) {
    container.invalidate(dailyPlanProvider);
    container.invalidate(checkpointsProvider);
  } else if (tab == 3) {
    container.invalidate(diagnosticsProvider);
    container.invalidate(allMistakesProvider);
    container.invalidate(dueMistakesProvider);
    container.invalidate(syllabusProgressProvider);
    container.invalidate(checkpointsProvider);
    container.invalidate(sprintHistoryProvider);
  }
}

/// Invalidates all backing providers for a top-level tab when it becomes active
/// or when mutations happen while it is already visible.
void invalidateTabData(WidgetRef ref, int tab) {
  if (tab == 0) {
    ref.invalidate(dailyPlanProvider);
    ref.invalidate(checkpointsProvider);
  } else if (tab == 3) {
    ref.invalidate(diagnosticsProvider);
    ref.invalidate(allMistakesProvider);
    ref.invalidate(dueMistakesProvider);
    ref.invalidate(syllabusProgressProvider);
    ref.invalidate(checkpointsProvider);
    ref.invalidate(sprintHistoryProvider);
  }
}

/// Marks tab `0` (Today) and/or tab `3` (Progress) stale on a [ProviderContainer].
void markOrInvalidateTabsForContainer(
  ProviderContainer container, {
  bool today = false,
  bool analytics = false,
  bool history = false,
}) {
  final currentTab = container.read(tabIndexProvider);
  final dirty = container.read(dirtyTabsProvider.notifier);
  if (today) {
    if (currentTab == 0) {
      invalidateTabDataForContainer(container, 0);
    } else {
      dirty.mark(0);
    }
  }
  if (analytics || history) {
    if (currentTab == 3) {
      invalidateTabDataForContainer(container, 3);
    } else {
      dirty.mark(3);
    }
  }
}

/// Marks tab `0` (Today) and/or tab `3` (Progress) stale, invalidating immediately
/// only when that tab is currently visible (otherwise deferred until next visit).
void markOrInvalidateTabs(
  WidgetRef ref, {
  bool today = false,
  bool analytics = false,
  bool history = false,
}) {
  final currentTab = ref.read(tabIndexProvider);
  final dirty = ref.read(dirtyTabsProvider.notifier);
  if (today) {
    if (currentTab == 0) {
      invalidateTabData(ref, 0);
    } else {
      dirty.mark(0);
    }
  }
  if (analytics || history) {
    if (currentTab == 3) {
      invalidateTabData(ref, 3);
    } else {
      dirty.mark(3);
    }
  }
}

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

/// Live unfinalized sprint session metadata shared across `SprintRunnerScreen`,
/// `AppShell` (`PopScope` / `onExitRequested`), and `sprint_launcher.dart`.
class ActiveSprintSession {
  final String sessionId;
  final int savedCount;
  final int totalCount;

  const ActiveSprintSession({
    required this.sessionId,
    required this.savedCount,
    required this.totalCount,
  });
}

class ActiveSprintSessionNotifier extends Notifier<ActiveSprintSession?> {
  @override
  ActiveSprintSession? build() => null;

  void set(ActiveSprintSession? value) => state = value;
}

/// Active unfinalized `mock_sessions` state once a sprint has >= 1 saved attempt.
final activeSprintSessionProvider =
    NotifierProvider<ActiveSprintSessionNotifier, ActiveSprintSession?>(
      ActiveSprintSessionNotifier.new,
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

/// Parses the JSON string stored under `user_prefs['theme_mode']`.
ThemeMode parseThemeModePref(String? raw) =>
    switch (decodeJsonStringPref(raw)) {
      'light' => ThemeMode.light,
      'dark' => ThemeMode.dark,
      _ => ThemeMode.system,
    };

/// Parses the JSON array stored under `user_prefs['focus_subjects']`.
List<String> decodeFocusSubjects(String? rawFocus) {
  if (rawFocus == null || rawFocus.isEmpty) return const [];
  try {
    final decoded = jsonDecode(rawFocus);
    if (decoded is List) {
      return [for (final s in decoded) s.toString()];
    }
  } catch (e) {
    if (kDebugMode) {
      debugPrint('Failed to parse focus_subjects pref: $e');
    }
  }
  return const [];
}

/// Decoded focus subjects list; rebuilds only when `focus_subjects` changes.
final focusSubjectsProvider = Provider<List<String>>((ref) {
  final raw = ref.watch(
    userPrefsProvider.select((a) => a.value?['focus_subjects']),
  );
  return decodeFocusSubjects(raw);
});

/// All mistakes in the active diagnostics window, unaffected by the chip filter.
final allMistakesProvider =
    FutureProvider.autoDispose<List<rust_api.MistakeRowDto>>((ref) async {
      final bridge = ref.watch(bridgeProvider);
      final window = ref.watch(diagnosticsWindowProvider);
      return bridge.getMistakes(
        windowDays: window,
        errorTag: null,
        dueOnly: false,
        limit: 200,
      );
    });

/// FSRS-due mistakes deduplicated by item (ignores diagnostics window cutoff).
final dueMistakesProvider =
    FutureProvider.autoDispose<List<rust_api.MistakeRowDto>>((ref) async {
      final bridge = ref.watch(bridgeProvider);
      return bridge.getMistakes(
        windowDays: 3650,
        errorTag: null,
        dueOnly: true,
        limit: 200,
      );
    });

final mistakeDueOnlyProvider =
    NotifierProvider.autoDispose<BoolSettingNotifier, bool>(
      () => BoolSettingNotifier(false),
    );

/// Filtered mistakes derived synchronously from [allMistakesProvider] or
/// [dueMistakesProvider] so chip switches incur zero extra SQLite queries.
final mistakesProvider =
    Provider.autoDispose<AsyncValue<List<rust_api.MistakeRowDto>>>((ref) {
      final dueOnly = ref.watch(mistakeDueOnlyProvider);
      final source = ref.watch(
        dueOnly ? dueMistakesProvider : allMistakesProvider,
      );
      final tag = ref.watch(mistakeTagFilterProvider);
      return source.whenData(
        (rows) =>
            tag == null ? rows : rows.where((m) => m.errorTag == tag).toList(),
      );
    });

final syllabusProgressProvider =
    FutureProvider.autoDispose<List<rust_api.TopicProgressDto>>((ref) async {
      return ref.watch(bridgeProvider).getSyllabusProgress();
    });

final checkpointsProvider =
    FutureProvider.autoDispose<List<rust_api.DiagnosticCheckpointDto>>((
      ref,
    ) async {
      return ref.watch(bridgeProvider).getCheckpoints();
    });

final savedQuestionsProvider =
    FutureProvider.autoDispose<List<rust_api.SavedQuestionRowDto>>((ref) async {
      return ref.watch(bridgeProvider).getSavedQuestions(limit: 200);
    });

/// Single-pass tag, false-mastery, and unique-item counts over the active
/// mistakes source (`dueMistakesProvider` when `dueOnly` is on, else window).
final mistakeCountsProvider =
    Provider.autoDispose<
      ({Map<String, int> byTag, int total, int uniqueItems, int falseMastery})
    >((ref) {
      final dueOnly = ref.watch(mistakeDueOnlyProvider);
      final rows =
          ref
              .watch(dueOnly ? dueMistakesProvider : allMistakesProvider)
              .value ??
          const [];
      final byTag = <String, int>{};
      final unique = <String>{};
      var falseMastery = 0;
      for (final m in rows) {
        unique.add(m.itemId);
        final tag = m.errorTag;
        if (tag != null) {
          byTag[tag] = (byTag[tag] ?? 0) + 1;
        }
        if (m.falseMastery) falseMastery++;
      }
      return (
        byTag: byTag,
        total: rows.length,
        uniqueItems: unique.length,
        falseMastery: falseMastery,
      );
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
