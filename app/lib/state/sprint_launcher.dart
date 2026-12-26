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
  ref.read(activeSprintSessionIdProvider.notifier).set(null);
}

/// Launches or switches into a Sprint queue safely.
///
/// - If an identical queue is already loaded, jumps to [startIndex] without
///   resetting saved attempts or prompting.
/// - If an active unfinalized sprint session exists
///   (`activeSprintSessionIdProvider != null`), asks the user to confirm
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

  final activeSessionId = ref.read(activeSprintSessionIdProvider);
  if (activeSessionId != null) {
    final replace = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Replace active sprint?'),
        content: const Text(
          'Your current sprint has saved attempts. Replacing it will save and '
          'close that session in Sprint History before starting the new queue.',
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
    try {
      await ref
          .read(bridgeProvider)
          .finishSprintSession(sessionId: activeSessionId);
      ref.invalidate(sprintHistoryProvider);
    } catch (e) {
      if (kDebugMode) {
        debugPrint(
          'Failed to finalize previous sprint session $activeSessionId: $e',
        );
      }
    }
    ref.read(activeSprintSessionIdProvider.notifier).set(null);
  }

  ref.read(sprintSessionModeProvider.notifier).set(mode);
  ref.read(sprintOriginTabProvider.notifier).set(originTab);
  ref.read(sprintStartIndexProvider.notifier).set(startIndex);
  ref.read(sprintQueueProvider.notifier).set(questionIds);
  ref.read(tabIndexProvider.notifier).set(1);
  return true;
}
