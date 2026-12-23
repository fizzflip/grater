import 'package:flutter_riverpod/flutter_riverpod.dart';
import '../bridge/api.dart' as rust_api;

final budgetMinsProvider = StateProvider<int>((ref) => 60);
final diagnosticsWindowProvider = StateProvider<int>((ref) => 14);
final tabIndexProvider = StateProvider<int>((ref) => 0);

/// Question IDs for the active sprint (populated by Today / Analytics / Sprint tab).
final sprintQueueProvider = StateProvider<List<String>>((ref) => <String>[]);

final examDateProvider = FutureProvider.autoDispose<String?>((ref) async {
  return rust_api.getExamDate();
});

final dailyPlanProvider =
    FutureProvider.autoDispose<rust_api.DailyPlanDto>((ref) async {
  ref.watch(budgetMinsProvider);
  return rust_api.getDailyPlan(budgetMins: ref.read(budgetMinsProvider));
});

final diagnosticsProvider =
    FutureProvider.autoDispose<rust_api.DiagnosticDashboardDto>((ref) async {
  ref.watch(diagnosticsWindowProvider);
  return rust_api.getDiagnostics(
      windowDays: ref.read(diagnosticsWindowProvider));
});
