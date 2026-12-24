import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import '../../bridge/api.dart' as rust_api;
import '../../state/providers.dart';

class TodayScreen extends ConsumerWidget {
  const TodayScreen({super.key});

  Future<void> _pickExamDate(
    BuildContext context,
    WidgetRef ref,
    String? currentExamIso,
  ) async {
    final now = DateTime.now();
    final firstDate = DateTime(now.year, now.month, now.day);
    final lastDate = DateTime(now.year + 2, now.month, now.day);
    final parsedCurrent =
        currentExamIso == null ? null : DateTime.tryParse(currentExamIso);
    final fallback = DateTime(now.year, now.month, now.day + 47);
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
    final iso = '${picked.year.toString().padLeft(4, '0')}-'
        '${picked.month.toString().padLeft(2, '0')}-'
        '${picked.day.toString().padLeft(2, '0')}';
    try {
      await ref.read(bridgeProvider).setExamDate(examDateIso: iso);
      if (!context.mounted) return;
      ref.invalidate(examDateProvider);
      ref.invalidate(dailyPlanProvider);
    } catch (e) {
      if (!context.mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Failed to save exam date: $e')),
      );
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
    final titles = ref.watch(topicTitlesProvider).valueOrNull ?? const {};
    final examIso = examAsync.valueOrNull;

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
          final today = DateTime.now();
          final todayUtc = DateTime.utc(today.year, today.month, today.day);
          final parsedExam =
              examIso == null ? null : DateTime.tryParse(examIso);
          final examUtc = parsedExam == null
              ? null
              : DateTime.utc(parsedExam.year, parsedExam.month, parsedExam.day);
          final daysLeft = examUtc?.difference(todayUtc).inDays;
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
                    ref.read(budgetMinsProvider.notifier).state = s.first,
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
                        ref.read(sprintQueueProvider.notifier).state =
                            questionIds;
                        ref.read(tabIndexProvider.notifier).state = 1;
                      },
                icon: const Icon(Icons.play_arrow),
                label: Text(
                  'Start Daily Sprint (${questionIds.length} questions)',
                ),
              ),
              const SizedBox(height: 16),
              Text(
                'Queue preview',
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              for (final item in plan.items)
                ListTile(
                  dense: true,
                  leading: const Icon(Icons.quiz_outlined, size: 20),
                  title: Text(
                    '${titles[item.topicId] ?? item.topicId} · ${_bucketLabel(item.bucket)}',
                  ),
                  subtitle: Text(item.rationale),
                  trailing: Text('${(item.estSecs / 60).ceil()}m'),
                ),
            ],
          );
        },
      ),
    );
  }
}
