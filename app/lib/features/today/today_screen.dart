import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../bridge/api.dart' as rust_api;
import '../../state/providers.dart';

class TodayScreen extends ConsumerWidget {
  const TodayScreen({super.key});

  /// First Saturday of the next upcoming February (GATE CS exam window).
  DateTime _nextGateExamFallback(DateTime now) {
    final year = now.month <= 2 ? now.year : now.year + 1;
    final feb1 = DateTime(year, 2, 1);
    final offset = (DateTime.saturday - feb1.weekday + 7) % 7;
    var candidate = DateTime(year, 2, 1 + offset);
    if (!candidate.isAfter(DateTime(now.year, now.month, now.day))) {
      final nextFeb1 = DateTime(year + 1, 2, 1);
      final nextOffset = (DateTime.saturday - nextFeb1.weekday + 7) % 7;
      candidate = DateTime(year + 1, 2, 1 + nextOffset);
    }
    return candidate;
  }

  Future<void> _pickExamDate(
    BuildContext context,
    WidgetRef ref,
    String? currentExamIso,
  ) async {
    final now = DateTime.now();
    final firstDate = DateTime(now.year, now.month, now.day);
    final lastDate = DateTime(now.year + 2, now.month, now.day);
    final parsedCurrent = currentExamIso == null
        ? null
        : DateTime.tryParse(currentExamIso);
    final fallback = _nextGateExamFallback(now);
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
    if (picked == null || !context.mounted) return;
    final iso =
        '${picked.year.toString().padLeft(4, '0')}-'
        '${picked.month.toString().padLeft(2, '0')}-'
        '${picked.day.toString().padLeft(2, '0')}';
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

  String _countdownHeadline(int? daysLeft) {
    if (daysLeft == null) return 'Set your exam date';
    if (daysLeft < 0) return 'Exam date passed';
    if (daysLeft == 0) return 'Exam day!';
    return '$daysLeft days to GATE CS';
  }

  String _bucketLabel(rust_api.PlanBucketDto bucket) => switch (bucket) {
    rust_api.PlanBucketDto.decayRescue => 'Decay rescue',
    rust_api.PlanBucketDto.prereqRemediation => 'Prereq remediation',
    rust_api.PlanBucketDto.roiFrontier => 'ROI frontier',
    rust_api.PlanBucketDto.detox => 'Detox',
  };

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final budget = ref.watch(budgetMinsProvider);
    final planAsync = ref.watch(dailyPlanProvider);
    final examAsync = ref.watch(examDateProvider);
    final titles = ref.watch(topicTitlesProvider).value ?? const {};
    final examIso = examAsync.value;

    return Scaffold(
      appBar: AppBar(
        title: const Text('grater · Today'),
        actions: [
          IconButton(
            tooltip: 'Set exam date',
            icon: const Icon(Icons.event),
            onPressed: () => _pickExamDate(context, ref, examIso),
          ),
          const SizedBox(width: 8),
        ],
      ),
      body: planAsync.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (e, _) => Center(child: Text('Error building plan: $e')),
        data: (plan) {
          final questionIds = plan.items.map((i) => i.itemId).toList();
          // Use Rust's exam countdown so Today matches FSRS's retention ratchet.
          final daysLeft = examIso == null ? null : plan.daysToExam;
          final bucketCounts = <rust_api.PlanBucketDto, int>{};
          for (final item in plan.items) {
            bucketCounts[item.bucket] = (bucketCounts[item.bucket] ?? 0) + 1;
          }

          return ListView(
            padding: const EdgeInsets.all(16),
            children: [
              Card(
                child: Padding(
                  padding: const EdgeInsets.all(16),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _countdownHeadline(daysLeft),
                        style: Theme.of(context).textTheme.headlineSmall,
                      ),
                      const SizedBox(height: 4),
                      Text(
                        'FSRS target retention: ${(plan.targetRetention * 100).toStringAsFixed(0)}%'
                        ' · exam ${examIso ?? 'not set'}',
                      ),
                      if (daysLeft == null) ...[
                        const SizedBox(height: 10),
                        OutlinedButton.icon(
                          onPressed: () => _pickExamDate(context, ref, examIso),
                          icon: const Icon(Icons.event),
                          label: const Text('Choose exam date'),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
              const SizedBox(height: 12),
              Text(
                'Daily time budget',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              SegmentedButton<int>(
                segments: const [
                  ButtonSegment(value: 30, label: Text('30m')),
                  ButtonSegment(value: 60, label: Text('60m')),
                  ButtonSegment(value: 90, label: Text('90m')),
                  ButtonSegment(value: 120, label: Text('120m')),
                ],
                selected: {budget},
                onSelectionChanged: (s) =>
                    ref.read(budgetMinsProvider.notifier).set(s.first),
              ),
              const SizedBox(height: 16),
              Wrap(
                spacing: 8,
                runSpacing: 8,
                children: [
                  for (final entry in bucketCounts.entries)
                    Chip(
                      label: Text('${_bucketLabel(entry.key)}: ${entry.value}'),
                    ),
                  Chip(label: Text('~${plan.totalEstMins}m')),
                ],
              ),
              const SizedBox(height: 16),
              FilledButton.icon(
                onPressed: questionIds.isEmpty
                    ? null
                    : () {
                        ref.read(sprintOriginTabProvider.notifier).set(0);
                        ref.read(sprintStartIndexProvider.notifier).set(0);
                        ref.read(sprintQueueProvider.notifier).set(questionIds);
                        ref.read(tabIndexProvider.notifier).set(1);
                      },
                icon: const Icon(Icons.play_arrow),
                label: Text(
                  'Start Daily Sprint (${questionIds.length} '
                  '${questionIds.length == 1 ? 'question' : 'questions'})',
                ),
              ),
              const SizedBox(height: 16),
              Text(
                'Queue preview',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              for (var idx = 0; idx < plan.items.length; idx++)
                ListTile(
                  dense: true,
                  leading: const Icon(Icons.quiz_outlined, size: 20),
                  title: Text(
                    '${titles[plan.items[idx].topicId] ?? plan.items[idx].topicId}'
                    ' · ${_bucketLabel(plan.items[idx].bucket)}',
                  ),
                  subtitle: Text(plan.items[idx].rationale),
                  trailing: Text('${(plan.items[idx].estSecs / 60).ceil()}m'),
                  onTap: () {
                    ref.read(sprintOriginTabProvider.notifier).set(0);
                    ref.read(sprintStartIndexProvider.notifier).set(idx);
                    ref.read(sprintQueueProvider.notifier).set(questionIds);
                    ref.read(tabIndexProvider.notifier).set(1);
                  },
                ),
            ],
          );
        },
      ),
    );
  }
}
