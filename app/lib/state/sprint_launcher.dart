import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../theme/grater_theme.dart';
import 'providers.dart';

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

/// Finalizes the currently active sprint session in SQLite (if any) and clears
/// [activeSprintSessionProvider] atomically so callers never double-finalize or
/// leave stale session references across exit paths.
Future<void> finishActiveSprintSession(
  WidgetRef ref, {
  Duration timeout = const Duration(seconds: 2),
}) async {
  final active = ref.read(activeSprintSessionProvider);
  if (active == null) return;
  ref.read(activeSprintSessionProvider.notifier).set(null);
  try {
    await ref
        .read(bridgeProvider)
        .finishSprintSession(sessionId: active.sessionId)
        .timeout(timeout);
    markOrInvalidateTabs(ref, history: true);
  } catch (e) {
    if (kDebugMode) {
      debugPrint('Failed to finish active sprint ${active.sessionId}: $e');
    }
  }
}

/// Launches or switches into a Sprint queue safely.
///
/// - If an identical queue is already loaded, jumps to [startIndex] without
///   resetting saved attempts or prompting.
/// - If an active unfinalized sprint session exists
///   (`activeSprintSessionProvider != null`), asks the user to confirm
///   replacement and finalizes the old session in SQLite before swapping
///   providers atomically so `mock_sessions` rows are never orphaned.
Future<bool> launchSprintQueue(
  BuildContext context,
  WidgetRef ref, {
  required List<String> questionIds,
  required String mode,
  required int originTab,
  int startIndex = 0,
}) async {
  if (questionIds.isEmpty) return false;
  final currentQueue = ref.read(sprintQueueProvider);
  if (listEquals(currentQueue, questionIds)) {
    ref.read(sprintOriginTabProvider.notifier).set(originTab);
    ref.read(sprintStartIndexProvider.notifier).set(startIndex);
    ref.read(tabIndexProvider.notifier).set(1);
    return true;
  }

  final active = ref.read(activeSprintSessionProvider);
  if (active != null) {
    final replace = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Replace active sprint?'),
        content: Text(
          '${active.savedCount} of ${active.totalCount} questions are saved in '
          'your current sprint. Replacing it will save and close that session '
          'in Sprint History before starting the new queue.',
        ),
        actions: [
          Row(
            children: [
              Expanded(
                child: OutlinedButton(
                  onPressed: () => Navigator.pop(ctx, false),
                  child: const Text('Keep current'),
                ),
              ),
              const SizedBox(width: GraterTokens.sm),
              Expanded(
                child: FilledButton(
                  onPressed: () => Navigator.pop(ctx, true),
                  child: const Text('Replace sprint'),
                ),
              ),
            ],
          ),
        ],
      ),
    );
    if (replace != true || !context.mounted) return false;
    await finishActiveSprintSession(ref);
  }

  ref.read(sprintSessionModeProvider.notifier).set(mode);
  ref.read(sprintOriginTabProvider.notifier).set(originTab);
  ref.read(sprintStartIndexProvider.notifier).set(startIndex);
  ref.read(sprintQueueProvider.notifier).set(questionIds);
  ref.read(tabIndexProvider.notifier).set(1);
  return true;
}

/// Fetches gradeable questions for [topicId] and launches a focused
/// `TOPIC_DRILL` starting at `1 / N`. When [leadItemId] is provided, it is
/// placed first and deduplicated so tapping a queue row never drops the user
/// midway into the full daily sprint.
Future<bool> launchTopicDrill(
  BuildContext context,
  WidgetRef ref, {
  required String topicId,
  required String topicTitle,
  required int originTab,
  String? leadItemId,
  int limit = 8,
}) async {
  try {
    final fetched = await ref
        .read(bridgeProvider)
        .getTopicQuestionIds(topicId: topicId, limit: limit);
    if (!context.mounted) return false;
    final seen = <String>{};
    final ordered = <String>[];
    if (leadItemId != null && leadItemId.isNotEmpty) {
      if (seen.add(leadItemId)) ordered.add(leadItemId);
    }
    for (final id in fetched) {
      if (ordered.length >= limit) break;
      if (seen.add(id)) ordered.add(id);
    }
    if (ordered.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('No active questions for $topicTitle')),
      );
      return false;
    }
    return await launchSprintQueue(
      context,
      ref,
      questionIds: ordered,
      mode: 'TOPIC_DRILL',
      originTab: originTab,
    );
  } catch (e) {
    if (context.mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Error: $e')));
    }
    return false;
  }
}
