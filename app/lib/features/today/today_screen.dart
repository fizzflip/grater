import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import '../../theme/app_icons.dart';

import '../../bridge/api.dart' as rust_api;
import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/exam_date_picker.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/sprint_dialogs.dart';
import '../settings/settings_screen.dart';

class TodayScreen extends ConsumerWidget {
  const TodayScreen({super.key});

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

  (IconData, Color) _bucketStyle(
    rust_api.PlanBucketDto bucket,
    ColorScheme cs,
    bool dark,
  ) => switch (bucket) {
    rust_api.PlanBucketDto.roiFrontier => (
      PhosphorIconsRegular.trendUp,
      cs.primary,
    ),
    rust_api.PlanBucketDto.decayRescue => (
      PhosphorIconsRegular.clockCounterClockwise,
      GraterTokens.warning(dark),
    ),
    rust_api.PlanBucketDto.detox => (
      PhosphorIconsRegular.firstAidKit,
      cs.error,
    ),
    rust_api.PlanBucketDto.prereqRemediation => (
      PhosphorIconsRegular.gitBranch,
      cs.secondary,
    ),
  };

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final budget = ref.watch(budgetMinsProvider);
    final planAsync = ref.watch(dailyPlanProvider);
    final examIso = ref.watch(examDateProvider.select((a) => a.value));
    final titles = ref.watch(
      topicTitlesProvider.select((a) => a.value ?? const <String, String>{}),
    );

    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final wide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;

    return Scaffold(
      appBar: AppBar(
        title: Text(
          'grater',
          style: tt.headlineMedium?.copyWith(color: cs.onSurface),
        ),
        actions: [
          IconButton(
            tooltip: 'Settings',
            icon: PhosphorIcon(PhosphorIconsRegular.gear, size: 20),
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
            maxWidth: 768,
            child: CustomScrollView(
              slivers: [
                SliverPadding(
                  padding: const EdgeInsets.fromLTRB(
                    GraterTokens.pageMargin,
                    GraterTokens.pageMargin,
                    GraterTokens.pageMargin,
                    0,
                  ),
                  sliver: SliverToBoxAdapter(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        const SizedBox(height: GraterTokens.xs),
                        // Open typographic hero anchor on surface (no card wrapper).
                        Text(
                          _countdownHeadline(daysLeft),
                          style: (wide ? tt.displayLarge : tt.displayMedium)
                              ?.copyWith(color: cs.onSurface),
                        ),
                        const SizedBox(height: GraterTokens.xs),
                        Text(
                          'FSRS target retention: ${(plan.targetRetention * 100).toStringAsFixed(0)}%'
                          ' · ${budget}m daily target',
                          style: tt.bodyMedium?.copyWith(
                            color: cs.onSurfaceVariant,
                            fontFeatures: const [FontFeature.tabularFigures()],
                          ),
                        ),
                        if (daysLeft == null) ...[
                          const SizedBox(height: GraterTokens.sm),
                          Align(
                            alignment: Alignment.centerLeft,
                            child: ActionChip(
                              avatar: PhosphorIcon(
                                PhosphorIconsRegular.calendarBlank,
                                size: 16,
                              ),
                              label: const Text('Choose exam date'),
                              onPressed: () => pickAndSaveGateExamDate(
                                context,
                                ref,
                                currentExamIso: examIso,
                              ),
                            ),
                          ),
                        ],
                        const SizedBox(height: GraterTokens.lg),
                        Wrap(
                          spacing: GraterTokens.sm,
                          runSpacing: GraterTokens.sm,
                          children: [
                            for (final entry in bucketCounts.entries)
                              Container(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: GraterTokens.md,
                                  vertical: GraterTokens.xs,
                                ),
                                decoration: BoxDecoration(
                                  color: cs.surfaceContainer,
                                  borderRadius: BorderRadius.circular(9999),
                                ),
                                child: Text(
                                  '${_bucketLabel(entry.key)}: ${entry.value}',
                                  style: tt.labelMedium?.copyWith(
                                    color: cs.onSurface,
                                    fontFeatures: const [
                                      FontFeature.tabularFigures(),
                                    ],
                                  ),
                                ),
                              ),
                            Container(
                              padding: const EdgeInsets.symmetric(
                                horizontal: GraterTokens.md,
                                vertical: GraterTokens.xs,
                              ),
                              decoration: BoxDecoration(
                                color: cs.secondaryContainer,
                                borderRadius: BorderRadius.circular(9999),
                              ),
                              child: Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  PhosphorIcon(
                                    PhosphorIconsRegular.timer,
                                    size: 16,
                                    color: cs.onSecondaryContainer,
                                  ),
                                  const SizedBox(width: GraterTokens.xs),
                                  Text(
                                    '~${plan.totalEstMins}m',
                                    style: tt.labelMedium?.copyWith(
                                      color: cs.onSecondaryContainer,
                                      fontFeatures: const [
                                        FontFeature.tabularFigures(),
                                      ],
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ],
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        SizedBox(
                          width: double.infinity,
                          child: FilledButton.icon(
                            onPressed: questionIds.isEmpty
                                ? null
                                : () => launchSprintQueueWithDialog(
                                    context,
                                    ref,
                                    questionIds: questionIds,
                                    mode: 'DAILY_SPRINT',
                                    originTab: 0,
                                  ),
                            icon: PhosphorIcon(
                              PhosphorIconsFill.play,
                              size: 18,
                            ),
                            label: Text(
                              'Start Daily Sprint (${questionIds.length} '
                              '${questionIds.length == 1 ? 'question' : 'questions'})',
                            ),
                          ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        const Divider(height: 1),
                        const SizedBox(height: GraterTokens.sm),
                        SizedBox(
                          width: double.infinity,
                          child: Wrap(
                            alignment: WrapAlignment.spaceBetween,
                            crossAxisAlignment: WrapCrossAlignment.center,
                            spacing: GraterTokens.sm,
                            runSpacing: GraterTokens.xs,
                            children: [
                              Text(
                                'Queue preview',
                                style: tt.titleSmall?.copyWith(
                                  color: cs.onSurfaceVariant,
                                ),
                              ),
                              Text(
                                '${plan.items.length} items queued',
                                style: tt.bodySmall?.copyWith(
                                  fontFeatures: const [
                                    FontFeature.tabularFigures(),
                                  ],
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(height: GraterTokens.xs),
                      ],
                    ),
                  ),
                ),
                // Open lazy divide-y queue list (no enclosing card).
                SliverPadding(
                  padding: EdgeInsets.fromLTRB(
                    GraterTokens.pageMargin,
                    0,
                    GraterTokens.pageMargin,
                    GraterTokens.xl + MediaQuery.paddingOf(context).bottom,
                  ),
                  sliver: SliverList.separated(
                    itemCount: plan.items.length,
                    separatorBuilder: (_, _) => const Divider(height: 1),
                    itemBuilder: (ctx, idx) {
                      final item = plan.items[idx];
                      final (icon, iconColor) = _bucketStyle(
                        item.bucket,
                        cs,
                        dark,
                      );
                      return Semantics(
                        hint: 'Starts a focused drill for this topic',
                        child: InkWell(
                          onTap: () => launchTopicDrillWithFeedback(
                            ctx,
                            ref,
                            topicId: item.topicId,
                            topicTitle: titles[item.topicId] ?? item.topicId,
                            originTab: 0,
                            leadItemId: item.itemId,
                          ),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              vertical: GraterTokens.md,
                            ),
                            child: Row(
                              children: [
                                PhosphorIcon(icon, size: 20, color: iconColor),
                                const SizedBox(width: GraterTokens.md),
                                Expanded(
                                  child: Column(
                                    crossAxisAlignment:
                                        CrossAxisAlignment.start,
                                    children: [
                                      Text(
                                        '${titles[item.topicId] ?? item.topicId}'
                                        ' · ${_bucketLabel(item.bucket)}',
                                        style: tt.titleSmall,
                                      ),
                                      const SizedBox(height: GraterTokens.xs),
                                      Text(item.rationale, style: tt.bodySmall),
                                    ],
                                  ),
                                ),
                                const SizedBox(width: GraterTokens.sm),
                                Text(
                                  '${(item.estSecs / 60).ceil()}m',
                                  style: GraterTokens.captionMono.copyWith(
                                    color: cs.onSurfaceVariant,
                                  ),
                                ),
                              ],
                            ),
                          ),
                        ),
                      );
                    },
                  ),
                ),
              ],
            ),
          );
        },
      ),
    );
  }
}
