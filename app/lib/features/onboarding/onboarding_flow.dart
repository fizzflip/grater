import 'dart:convert';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

/// 3-step first-run flow copied from the Stitch design:
/// Welcome → Schedule (exam date + daily budget) → Focus Topics → Today.
class OnboardingFlow extends ConsumerStatefulWidget {
  final VoidCallback? onFinished;
  const OnboardingFlow({super.key, this.onFinished});

  @override
  ConsumerState<OnboardingFlow> createState() => _OnboardingFlowState();
}

class _OnboardingFlowState extends ConsumerState<OnboardingFlow> {
  int _step = 0;
  String? _examDate;
  final Set<String> _subjects = {'coa', 'os'};

  Future<void> _finish({bool savePrefs = true}) async {
    // Keep choices already made before Skip; Skip only omits focus subjects.
    if (_examDate != null) {
      await ref.read(bridgeProvider).setExamDate(examDateIso: _examDate!);
    }
    await ref
        .read(bridgeProvider)
        .setUserPref(
          key: 'budget_mins',
          valJson: '${ref.read(budgetMinsProvider)}',
        );
    if (savePrefs) {
      await ref
          .read(bridgeProvider)
          .setUserPref(
            key: 'focus_subjects',
            valJson: jsonEncode(_subjects.toList()..sort()),
          );
    }
    ref.invalidate(examDateProvider);
    ref.invalidate(userPrefsProvider);
    ref.invalidate(dailyPlanProvider);
    await ref
        .read(bridgeProvider)
        .setUserPref(key: 'onboarding_done', valJson: 'true');
    if (!mounted) return;
    ref.read(tabIndexProvider.notifier).set(0);
    final done = widget.onFinished;
    if (done != null) {
      done();
    } else if (Navigator.of(context).canPop()) {
      Navigator.of(context).pop();
    }
  }

  Future<void> _pickExamDate() async {
    final now = DateTime.now();
    final picked = await showDatePicker(
      context: context,
      initialDate: DateTime(now.year, now.month, now.day + 47),
      firstDate: now,
      lastDate: DateTime(now.year + 2),
      helpText: 'Select your GATE 2027 exam date',
    );
    if (picked == null || !mounted) return;
    setState(() {
      _examDate =
          '${picked.year.toString().padLeft(4, '0')}-'
          '${picked.month.toString().padLeft(2, '0')}-'
          '${picked.day.toString().padLeft(2, '0')}';
    });
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final budget = ref.watch(budgetMinsProvider);

    return Scaffold(
      appBar: AppBar(
        title: Text(
          'grater · ${const ['Welcome', 'Schedule', 'Focus Topics'][_step]}',
        ),
        actions: [TextButton(onPressed: _finish, child: const Text('Skip'))],
      ),
      body: ResponsiveColumn(
        maxWidth: 640,
        child: SingleChildScrollView(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              LinearProgressIndicator(
                value: (_step + 1) / 3,
                backgroundColor: cs.surfaceContainerHighest,
                minHeight: 4,
              ),
              const SizedBox(height: GraterTokens.section),
              if (_step == 0) ...[
                Text(
                  'Onboarding step 1 of 3',
                  style: tt.labelMedium?.copyWith(color: cs.primary),
                ),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  'Revise GATE CS by marks per hour',
                  style: tt.headlineLarge,
                ),
                const SizedBox(height: GraterTokens.md),
                Text(
                  'grater schedules past GATE CS questions right before memory fades, '
                  'and trains you to skip traps before they cost negative marks.',
                  style: tt.bodyMedium,
                ),
                const SizedBox(height: GraterTokens.xl),
                for (final feature in const [
                  (
                    'FSRS decay scheduling',
                    'Targets your retention window so high-weight topics stay fresh until exam day.',
                  ),
                  (
                    'Confidence-calibrated sprints',
                    'Submit with Guess, 50-50, or Sure in one tap to spot reckless negative-mark habits.',
                  ),
                  (
                    '100% offline & distraction-free',
                    'Your entire GATE CS corpus and FSRS history live locally on your device.',
                  ),
                ]) ...[
                  GraterCard(
                    padding: const EdgeInsets.all(GraterTokens.md),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        PhosphorIcon(
                          PhosphorIconsFill.checkCircle,
                          size: 20,
                          color: cs.primary,
                        ),
                        const SizedBox(width: GraterTokens.md),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(feature.$1, style: tt.titleSmall),
                              const SizedBox(height: GraterTokens.xs),
                              Text(feature.$2, style: tt.bodySmall),
                            ],
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(height: GraterTokens.sm),
                ],
                const SizedBox(height: GraterTokens.lg),
                FilledButton(
                  onPressed: () => setState(() => _step = 1),
                  child: const Text('Set exam date'),
                ),
              ] else if (_step == 1) ...[
                Text(
                  'Onboarding step 2 of 3',
                  style: tt.labelMedium?.copyWith(color: cs.primary),
                ),
                const SizedBox(height: GraterTokens.sm),
                Text('When is your exam?', style: tt.headlineLarge),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  'FSRS scales your target retention automatically as GATE CS approaches.',
                  style: tt.bodyMedium,
                ),
                const SizedBox(height: GraterTokens.xl),
                GraterCard(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Target exam date', style: tt.titleSmall),
                      const SizedBox(height: GraterTokens.sm),
                      OutlinedButton.icon(
                        onPressed: _pickExamDate,
                        icon: PhosphorIcon(
                          PhosphorIconsFill.calendarBlank,
                          size: 18,
                        ),
                        label: Text(_examDate ?? 'Choose exam date'),
                      ),
                      if (_examDate != null) ...[
                        const SizedBox(height: GraterTokens.sm),
                        Text(
                          'Exam $_examDate',
                          style: GraterTokens.captionMono,
                        ),
                      ],
                    ],
                  ),
                ),
                const SizedBox(height: GraterTokens.md),
                GraterCard(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Daily time budget', style: tt.titleSmall),
                      const SizedBox(height: GraterTokens.sm),
                      Text(
                        '~${(budget / 5).round()} questions/day',
                        style: tt.bodySmall,
                      ),
                      const SizedBox(height: GraterTokens.md),
                      Wrap(
                        spacing: GraterTokens.sm,
                        children: [
                          for (final m in const [30, 60, 90, 120])
                            ChoiceChip(
                              label: Text('${m}m'),
                              selected: budget == m,
                              onSelected: (_) =>
                                  ref.read(budgetMinsProvider.notifier).set(m),
                            ),
                        ],
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  'You can adjust your daily target anytime from Today.',
                  style: tt.bodySmall,
                ),
                const SizedBox(height: GraterTokens.xl),
                Wrap(
                  spacing: GraterTokens.sm,
                  runSpacing: GraterTokens.sm,
                  children: [
                    OutlinedButton(
                      onPressed: () => setState(() => _step = 0),
                      child: const Text('Back'),
                    ),
                    FilledButton(
                      onPressed: () => setState(() => _step = 2),
                      child: const Text('Pick focus areas'),
                    ),
                  ],
                ),
              ] else ...[
                Text(
                  'Onboarding step 3 of 3',
                  style: tt.labelMedium?.copyWith(color: cs.primary),
                ),
                const SizedBox(height: GraterTokens.sm),
                Text('Which subjects feel shaky?', style: tt.headlineLarge),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  "We'll weight your first sprint toward these. Optional—FSRS adapts "
                  'from your answers either way.',
                  style: tt.bodyMedium,
                ),
                const SizedBox(height: GraterTokens.lg),
                Row(
                  mainAxisAlignment: MainAxisAlignment.spaceBetween,
                  children: [
                    Text(
                      'GATE CS subjects',
                      style: tt.labelMedium?.copyWith(
                        color: Theme.of(context).colorScheme.onSurfaceVariant,
                      ),
                    ),
                    Text(
                      '${_subjects.length} selected',
                      style: GraterTokens.captionMono.copyWith(
                        color: Theme.of(context).colorScheme.primary,
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: GraterTokens.sm),
                LayoutBuilder(
                  builder: (ctx, box) {
                    final columns = box.maxWidth >= 640 ? 2 : 1;
                    final gap = GraterTokens.sm;
                    final cell = (box.maxWidth - gap * (columns - 1)) / columns;
                    const subjects = [
                      ('coa', 'COA', 'Cache, pipelining, ISA'),
                      ('os', 'Operating Systems', 'Sync, deadlocks, paging'),
                      ('algo', 'Algorithms', 'DP, graphs, recurrences'),
                      ('dbms', 'DBMS', 'SQL, B+ trees, serializability'),
                      ('cn', 'Computer Networks', 'TCP, routing, subnetting'),
                      ('toc', 'TOC & Compilers', 'DFA, decidability, parsing'),
                      ('ds', 'Data Structures', 'Trees, heaps, hashing'),
                      ('em', 'Discrete Math', 'Logic, combinatorics, groups'),
                    ];
                    return Wrap(
                      spacing: gap,
                      runSpacing: gap,
                      children: [
                        for (final sub in subjects)
                          SizedBox(
                            width: cell,
                            child: _SubjectCard(
                              selected: _subjects.contains(sub.$1),
                              title: sub.$2,
                              subtitle: sub.$3,
                              onTap: () => setState(() {
                                if (_subjects.contains(sub.$1)) {
                                  _subjects.remove(sub.$1);
                                } else {
                                  _subjects.add(sub.$1);
                                }
                              }),
                            ),
                          ),
                      ],
                    );
                  },
                ),
                const SizedBox(height: GraterTokens.xl),
                Wrap(
                  spacing: GraterTokens.sm,
                  runSpacing: GraterTokens.sm,
                  children: [
                    OutlinedButton(
                      onPressed: () => setState(() => _step = 1),
                      child: const Text('Back'),
                    ),
                    FilledButton(
                      onPressed: () => _finish(),
                      child: const Text('Start revising'),
                    ),
                  ],
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _SubjectCard extends StatelessWidget {
  final bool selected;
  final String title;
  final String subtitle;
  final VoidCallback onTap;

  const _SubjectCard({
    required this.selected,
    required this.title,
    required this.subtitle,
    required this.onTap,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Semantics(
      button: true,
      selected: selected,
      child: Material(
        color: Colors.transparent,
        borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
        child: InkWell(
          onTap: onTap,
          borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
          child: Container(
            padding: const EdgeInsets.all(GraterTokens.md),
            decoration: BoxDecoration(
              color: selected ? cs.secondaryContainer : cs.surfaceContainerLow,
              borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
              border: Border.all(
                color: selected ? cs.primary : cs.outlineVariant,
                width: selected ? 2 : 1,
              ),
            ),
            child: Row(
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      Text(
                        title,
                        style: tt.titleSmall?.copyWith(
                          color: selected
                              ? cs.onSecondaryContainer
                              : cs.onSurface,
                        ),
                      ),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        subtitle,
                        style: tt.bodySmall?.copyWith(
                          color: selected
                              ? cs.onSecondaryContainer.withValues(alpha: 0.8)
                              : cs.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
                if (selected) ...[
                  const SizedBox(width: GraterTokens.sm),
                  PhosphorIcon(
                    PhosphorIconsFill.checkCircle,
                    size: 20,
                    color: cs.onSecondaryContainer,
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}
