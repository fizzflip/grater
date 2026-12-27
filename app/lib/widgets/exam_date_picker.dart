import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../core/app_constants.dart';
import '../core/formatters.dart';
import '../state/providers.dart';

/// Shared midnight-normalized date picker returning canonical `YYYY-MM-DD`.
Future<String?> pickGateExamDate(
  BuildContext context, {
  String? currentExamIso,
}) async {
  final now = DateTime.now();
  final firstDate = DateTime(now.year, now.month, now.day);
  final lastDate = DateTime(now.year + 2, now.month, now.day);
  final parsedCurrent = currentExamIso == null
      ? null
      : DateTime.tryParse(currentExamIso);
  final fallback = nextGateExamFallback(now);
  var initialDate = parsedCurrent ?? fallback;
  if (initialDate.isBefore(firstDate)) initialDate = firstDate;
  if (initialDate.isAfter(lastDate)) initialDate = lastDate;

  final picked = await showDatePicker(
    context: context,
    initialDate: initialDate,
    firstDate: firstDate,
    lastDate: lastDate,
    helpText: 'Select your GATE 2027 exam date',
  );
  if (picked == null) return null;
  return formatIsoDate(picked);
}

/// Opens the GATE exam date picker, persists the result via [bridgeProvider],
/// and refreshes dependent providers.
Future<void> pickAndSaveGateExamDate(
  BuildContext context,
  WidgetRef ref, {
  String? currentExamIso,
}) async {
  final iso = await pickGateExamDate(context, currentExamIso: currentExamIso);
  if (iso == null || !context.mounted) return;
  try {
    await ref.read(bridgeProvider).setExamDate(examDateIso: iso);
    if (!context.mounted) return;
    ref.invalidate(examDateProvider);
    ref.invalidate(dailyPlanProvider);
  } catch (e) {
    if (!context.mounted) return;
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text('Failed to save exam date: $e')));
  }
}
