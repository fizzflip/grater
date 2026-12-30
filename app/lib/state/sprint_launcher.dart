import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'providers.dart';

/// Outcome returned by pure sprint launch helpers so UI layers own dialogs and snackbars.
sealed class SprintLaunchResult {
  const SprintLaunchResult();
}

final class SprintLaunched extends SprintLaunchResult {
  const SprintLaunched();
}

final class SprintLaunchCancelled extends SprintLaunchResult {
  const SprintLaunchCancelled();
}

final class SprintLaunchEmpty extends SprintLaunchResult {
  const SprintLaunchEmpty();
}

final class SprintLaunchError extends SprintLaunchResult {
  final Object error;
  const SprintLaunchError(this.error);
}

/// Resets all in-memory sprint providers on a [ProviderContainer].
void clearSprintStateForContainer(ProviderContainer container) {
  container.read(sprintQueueProvider.notifier).set(const []);
  container.read(sprintStartIndexProvider.notifier).set(0);
  container.read(sprintOriginTabProvider.notifier).set(0);
  container.read(sprintSessionModeProvider.notifier).set('DAILY_SPRINT');
  container.read(activeSprintSessionProvider.notifier).set(null);
}

/// Resets all in-memory sprint providers back to their idle defaults.
void clearSprintState(WidgetRef ref) {
  ref.read(sprintQueueProvider.notifier).set(const []);
  ref.read(sprintStartIndexProvider.notifier).set(0);
  ref.read(sprintOriginTabProvider.notifier).set(0);
  ref.read(sprintSessionModeProvider.notifier).set('DAILY_SPRINT');
  ref.read(activeSprintSessionProvider.notifier).set(null);
}

/// Clears in-memory sprint providers and returns to [targetTab] (or the
/// captured `sprintOriginTabProvider` when omitted).
void exitSprintToTab(WidgetRef ref, {int? targetTab}) {
  final origin = ref.read(sprintOriginTabProvider);
  final dest = targetTab ?? origin;
  clearSprintState(ref);
  ref.read(tabIndexProvider.notifier).set(dest);
}

Future<void> _finishActiveForContainer(
  ProviderContainer container, {
  Duration timeout = const Duration(seconds: 2),
}) async {
  final active = container.read(activeSprintSessionProvider);
  if (active == null) return;
  final bridge = container.read(bridgeProvider);
  container.read(activeSprintSessionProvider.notifier).set(null);
  try {
    await bridge
        .finishSprintSession(sessionId: active.sessionId)
        .timeout(timeout);
  } catch (e) {
    if (kDebugMode) {
      debugPrint('Failed to finish active sprint ${active.sessionId}: $e');
    }
    return;
  }
  markOrInvalidateTabsForContainer(container, history: true);
}

/// Finalizes the currently active sprint session in SQLite (if any) and clears
/// [activeSprintSessionProvider] atomically so callers never double-finalize or
/// leave stale session references across exit paths.
Future<void> finishActiveSprintSession(
  WidgetRef ref, {
  Duration timeout = const Duration(seconds: 2),
}) => _finishActiveForContainer(
  ProviderScope.containerOf(ref.context, listen: false),
  timeout: timeout,
);

/// Launches or switches into a Sprint queue safely without UI dependencies.
///
/// - If an identical queue is already loaded, jumps to [startIndex] without
///   resetting saved attempts or prompting.
/// - If an active unfinalized sprint session exists and [confirmReplace] is
///   provided, invokes it before finalizing the old session and swapping queues.
Future<SprintLaunchResult> launchSprintQueue(
  WidgetRef ref, {
  required List<String> questionIds,
  required String mode,
  required int originTab,
  int startIndex = 0,
  Future<bool> Function(ActiveSprintSession active)? confirmReplace,
}) async {
  if (questionIds.isEmpty) return const SprintLaunchEmpty();
  final container = ProviderScope.containerOf(ref.context, listen: false);
  final currentQueue = container.read(sprintQueueProvider);
  if (listEquals(currentQueue, questionIds)) {
    container.read(sprintSessionModeProvider.notifier).set(mode);
    container.read(sprintOriginTabProvider.notifier).set(originTab);
    container.read(sprintStartIndexProvider.notifier).set(startIndex);
    container.read(tabIndexProvider.notifier).set(1);
    return const SprintLaunched();
  }

  final active = container.read(activeSprintSessionProvider);
  if (active != null) {
    final replace = confirmReplace == null
        ? true
        : await confirmReplace(active);
    if (!replace) return const SprintLaunchCancelled();
    await _finishActiveForContainer(container);
  }

  container.read(sprintSessionModeProvider.notifier).set(mode);
  container.read(sprintOriginTabProvider.notifier).set(originTab);
  container.read(sprintStartIndexProvider.notifier).set(startIndex);
  container.read(sprintQueueProvider.notifier).set(questionIds);
  container.read(tabIndexProvider.notifier).set(1);
  return const SprintLaunched();
}

/// Fetches gradeable questions for [topicId] and launches a focused
/// `TOPIC_DRILL` starting at `1 / N`. When [leadItemId] is provided, it is
/// placed first and deduplicated so tapping a queue row never drops the user
/// midway into the full daily sprint.
Future<SprintLaunchResult> launchTopicDrill(
  WidgetRef ref, {
  required String topicId,
  required int originTab,
  String? leadItemId,
  int limit = 8,
  Future<bool> Function(ActiveSprintSession active)? confirmReplace,
}) async {
  final container = ProviderScope.containerOf(ref.context, listen: false);
  try {
    final fetched = await container
        .read(bridgeProvider)
        .getTopicQuestionIds(topicId: topicId, limit: limit);
    final seen = <String>{};
    final ordered = <String>[];
    if (leadItemId != null && leadItemId.isNotEmpty) {
      if (seen.add(leadItemId)) ordered.add(leadItemId);
    }
    for (final id in fetched) {
      if (ordered.length >= limit) break;
      if (seen.add(id)) ordered.add(id);
    }
    if (ordered.isEmpty) return const SprintLaunchEmpty();
    if (!ref.context.mounted) return const SprintLaunchCancelled();
    return await launchSprintQueue(
      ref,
      questionIds: ordered,
      mode: 'TOPIC_DRILL',
      originTab: originTab,
      confirmReplace: confirmReplace,
    );
  } catch (e) {
    return SprintLaunchError(e);
  }
}
