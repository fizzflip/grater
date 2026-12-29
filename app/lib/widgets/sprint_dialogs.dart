import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../state/providers.dart';
import '../state/sprint_launcher.dart';
import '../theme/grater_theme.dart';

/// Confirmation dialog shown when launching a new queue while a sprint is active.
/// Keeps the safe "Keep current" action emphasized identically to `showSprintExitDialog`.
Future<bool> showReplaceSprintDialog(
  BuildContext context,
  ActiveSprintSession active,
) async {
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
              child: FilledButton(
                onPressed: () => Navigator.pop(ctx, false),
                child: const Text('Keep current'),
              ),
            ),
            const SizedBox(width: GraterTokens.sm),
            Expanded(
              child: OutlinedButton(
                onPressed: () => Navigator.pop(ctx, true),
                child: const Text('Replace sprint'),
              ),
            ),
          ],
        ),
      ],
    ),
  );
  return replace == true && context.mounted;
}

/// UI wrapper around pure [launchSprintQueue] supplying the replace dialog.
Future<bool> launchSprintQueueWithDialog(
  BuildContext context,
  WidgetRef ref, {
  required List<String> questionIds,
  required String mode,
  required int originTab,
  int startIndex = 0,
}) async {
  final result = await launchSprintQueue(
    ref,
    questionIds: questionIds,
    mode: mode,
    originTab: originTab,
    startIndex: startIndex,
    confirmReplace: (active) => showReplaceSprintDialog(context, active),
  );
  return result is SprintLaunched;
}

/// UI wrapper around pure [launchTopicDrill] showing dialogs and snackbars.
Future<bool> launchTopicDrillWithFeedback(
  BuildContext context,
  WidgetRef ref, {
  required String topicId,
  required String topicTitle,
  required int originTab,
  String? leadItemId,
  int limit = 8,
}) async {
  final result = await launchTopicDrill(
    ref,
    topicId: topicId,
    originTab: originTab,
    leadItemId: leadItemId,
    limit: limit,
    confirmReplace: (active) async {
      if (!context.mounted) return false;
      return showReplaceSprintDialog(context, active);
    },
  );
  if (!context.mounted) return result is SprintLaunched;
  switch (result) {
    case SprintLaunched():
      return true;
    case SprintLaunchCancelled():
      return false;
    case SprintLaunchEmpty():
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('No active questions for $topicTitle')),
      );
      return false;
    case SprintLaunchError(:final error):
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Error: $error')));
      return false;
  }
}

/// Launches a user-initiated 2–3 question FTS5 BM25 sibling micro-drill
/// (never auto-massed into `DAILY_SPRINT`).
Future<bool> launchSimilarDrillWithFeedback(
  BuildContext context,
  WidgetRef ref, {
  required String questionId,
  required int originTab,
  int limit = 3,
}) async {
  try {
    final hits = await ref
        .read(bridgeProvider)
        .getSimilarQuestions(questionId: questionId, limit: limit);
    if (!context.mounted) return false;
    if (hits.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        const SnackBar(
          content: Text('No similar questions found in this topic'),
        ),
      );
      return false;
    }
    return await launchSprintQueueWithDialog(
      context,
      ref,
      questionIds: [for (final h in hits) h.entityId],
      mode: 'TOPIC_DRILL',
      originTab: originTab,
    );
  } catch (e) {
    if (!context.mounted) return false;
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(content: Text('Could not load similar questions: $e')),
    );
    return false;
  }
}
