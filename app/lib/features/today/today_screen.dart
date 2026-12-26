import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../bridge/api.dart' as rust_api;
import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../settings/settings_screen.dart';

class TodayScreen extends ConsumerWidget {
  const TodayScreen({super.key});

  Future<void> _pickExamDate(
    BuildContext context,
    WidgetRef ref,
    String? currentExamIso,
  ) async {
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

    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;

    return Scaffold(
      appBar: AppBar(
        title: Text(
          'grater',
          style: tt.titleMedium?.copyWith(color: cs.primary),
        ),
        actions: [
          IconButton(
            tooltip: 'Set exam date',
            icon: PhosphorIcon(PhosphorIconsFill.calendarBlank, size: 20),
            onPressed: () => _pickExamDate(context, ref, examIso),
          ),
          IconButton(
            tooltip: 'Settings',
            icon: PhosphorIcon(PhosphorIconsFill.gearSix, size: 20),
            onPressed: () => showSettingsSheet(context),
          ),
          const SizedBox(width: GraterTokens.sm),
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

          return ResponsiveColumn(
            maxWidth: 900,
            child: ListView(
              children: [
                GraterCard(
                  padding: const EdgeInsets.all(GraterTokens.lg),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        _countdownHeadline(daysLeft),
                        style: tt.displayMedium,
                      ),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        'FSRS target retention: ${(plan.targetRetention * 100).toStringAsFixed(0)}%'
                        ' · ${budget}m daily target',
                        style: tt.bodySmall,
                      ),
                      const SizedBox(height: GraterTokens.sm),
                      Text(
                        'Daily plan balanced for decay rescue and high-ROI frontier topics.',
                        style: tt.bodyMedium,
                      ),
                      if (daysLeft == null) ...[
                        const SizedBox(height: GraterTokens.md),
                        ActionChip(
                          avatar: PhosphorIcon(
                            PhosphorIconsFill.calendarBlank,
                            size: 16,
                          ),
                          label: const Text('Choose exam date'),
                          onPressed: () => _pickExamDate(context, ref, examIso),
                        ),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: GraterTokens.lg),
                Wrap(
                  spacing: GraterTokens.sm,
                  runSpacing: GraterTokens.sm,
                  children: [
                    for (final entry in bucketCounts.entries)
                      StatusBadge(
                        label: '${_bucketLabel(entry.key)}: ${entry.value}',
                      ),
                    StatusBadge(label: '~${plan.totalEstMins}m'),
                  ],
                ),
                const SizedBox(height: GraterTokens.lg),
                FilledButton.icon(
                  onPressed: questionIds.isEmpty
                      ? null
                      : () {
                          ref
                              .read(sprintSessionModeProvider.notifier)
                              .set('DAILY_SPRINT');
                          ref.read(sprintOriginTabProvider.notifier).set(0);
                          ref.read(sprintStartIndexProvider.notifier).set(0);
                          ref
                              .read(sprintQueueProvider.notifier)
                              .set(questionIds);
                          ref.read(tabIndexProvider.notifier).set(1);
                        },
                  icon: PhosphorIcon(PhosphorIconsFill.play, size: 18),
                  label: Text(
                    'Start Daily Sprint (${questionIds.length} '
                    '${questionIds.length == 1 ? 'question' : 'questions'})',
                  ),
                ),
                const SizedBox(height: GraterTokens.section),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Expanded(
                      child: Text('Queue preview', style: tt.titleMedium),
                    ),
                    Flexible(
                      child: Text(
                        '${plan.items.length} items queued',
                        style: tt.bodySmall,
                        textAlign: TextAlign.end,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: GraterTokens.sm),
                GraterCard(
                  padding: EdgeInsets.zero,
                  child: Column(
                    children: [
                      for (var idx = 0; idx < plan.items.length; idx++)
                        Material(
                          color: Colors.transparent,
                          child: ListTile(
                            dense: true,
                            leading: PhosphorIcon(
                              idx % 2 == 0
                                  ? PhosphorIconsFill.trendUp
                                  : PhosphorIconsFill.clockCountdown,
                              size: 20,
                              color: cs.primary,
                            ),
                            title: Text(
                              '${titles[plan.items[idx].topicId] ?? plan.items[idx].topicId}'
                              ' · ${_bucketLabel(plan.items[idx].bucket)}',
                              style: tt.titleSmall,
                            ),
                            subtitle: Text(
                              plan.items[idx].rationale,
                              style: tt.bodySmall,
                            ),
                            trailing: Text(
                              '${(plan.items[idx].estSecs / 60).ceil()}m',
                              style: GraterTokens.captionMono,
                            ),
                            onTap: () {
                              ref
                                  .read(sprintSessionModeProvider.notifier)
                                  .set('DAILY_SPRINT');
                              ref.read(sprintOriginTabProvider.notifier).set(0);
                              ref
                                  .read(sprintStartIndexProvider.notifier)
                                  .set(idx);
                              ref
                                  .read(sprintQueueProvider.notifier)
                                  .set(questionIds);
                              ref.read(tabIndexProvider.notifier).set(1);
                            },
                          ),
                        ),
                    ],
                  ),
                ),
                const SizedBox(height: GraterTokens.lg),
              ],
            ),
          );
        },
      ),
    );
  }
}
