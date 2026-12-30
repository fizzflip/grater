import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/app_constants.dart';
import '../../core/formatters.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/exam_date_picker.dart';
import '../../widgets/grater_widgets.dart';

const int _defaultTargetRetentionPct = 90;

/// 3-step first-run flow matching the Stitch HTML specs:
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
  bool _saving = false;
  final Set<String> _subjects = {'coa', 'os'};

  Future<void> _finish({bool savePrefs = true}) async {
    if (_saving) return;
    setState(() => _saving = true);
    final container = ProviderScope.containerOf(context, listen: false);
    try {
      final bridge = container.read(bridgeProvider);
      // Keep choices already made before Skip; Skip omits focus subjects.
      if (_examDate != null) {
        await bridge.setExamDate(examDateIso: _examDate!);
      }
      await bridge.setUserPref(
        key: 'budget_mins',
        valJson: '${container.read(budgetMinsProvider)}',
      );
      if (savePrefs) {
        await bridge.setUserPref(
          key: 'focus_subjects',
          valJson: jsonEncode(_subjects.toList()..sort()),
        );
      }
      await bridge.setUserPref(key: 'onboarding_done', valJson: 'true');
      container.invalidate(examDateProvider);
      container.invalidate(userPrefsProvider);
      container.invalidate(dailyPlanProvider);
      if (!mounted) return;
      container.read(tabIndexProvider.notifier).set(0);
      final done = widget.onFinished;
      if (done != null) {
        done();
      } else if (Navigator.of(context).canPop()) {
        Navigator.of(context).pop();
      }
    } catch (e) {
      if (!mounted) return;
      setState(() => _saving = false);
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Failed to finish setup: $e')));
    }
  }

  Future<void> _pickExamDate() async {
    final iso = await pickGateExamDate(context, currentExamIso: _examDate);
    if (iso == null || !mounted) return;
    setState(() => _examDate = iso);
  }

  int? _daysRemaining() {
    final raw = _examDate;
    if (raw == null) return null;
    final parsed = DateTime.tryParse(raw);
    if (parsed == null) return null;
    final now = DateTime.now();
    final today = DateTime.utc(now.year, now.month, now.day);
    final exam = DateTime.utc(parsed.year, parsed.month, parsed.day);
    return exam.difference(today).inDays;
  }

  void _toggleSubject(String id) {
    setState(() {
      if (_subjects.contains(id)) {
        _subjects.remove(id);
      } else {
        _subjects.add(id);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final budget = ref.watch(budgetMinsProvider);
    final primaryLabel = switch (_step) {
      0 => 'Set exam date',
      1 => 'Pick focus areas',
      _ => 'Start revising',
    };

    return Scaffold(
      appBar: AppBar(
        shape: const Border(),
        automaticallyImplyLeading: false,
        leading: _step > 0
            ? IconButton(
                tooltip: 'Back',
                icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
                onPressed: _saving ? null : () => setState(() => _step--),
              )
            : null,
        actions: [
          TextButton(
            onPressed: _saving ? null : () => _finish(savePrefs: false),
            child: const Text('Skip'),
          ),
          const SizedBox(width: GraterTokens.sm),
        ],
      ),
      body: Column(
        children: [
          LinearProgressIndicator(
            value: (_step + 1) / 3,
            backgroundColor: cs.surfaceContainerHighest,
            minHeight: 4,
          ),
          Expanded(
            child: ResponsiveColumn(
              maxWidth: 640,
              child: SingleChildScrollView(
                padding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.pageMargin,
                  vertical: GraterTokens.xl,
                ),
                child: switch (_step) {
                  0 => const _WelcomeStep(),
                  1 => _ScheduleStep(
                    examDate: _examDate,
                    daysRemaining: _daysRemaining(),
                    budget: budget,
                    onPickExamDate: _pickExamDate,
                    onBudgetChanged: (m) =>
                        ref.read(budgetMinsProvider.notifier).set(m),
                  ),
                  _ => _FocusTopicsStep(
                    selected: _subjects,
                    onToggle: _toggleSubject,
                  ),
                },
              ),
            ),
          ),
        ],
      ),
      bottomNavigationBar: GraterBottomActionBar(
        maxWidth: 640,
        child: SizedBox(
          width: double.infinity,
          child: FilledButton(
            onPressed: _saving
                ? null
                : () {
                    if (_step < 2) {
                      setState(() => _step++);
                    } else {
                      _finish();
                    }
                  },
            child: Row(
              mainAxisSize: MainAxisSize.min,
              children: [
                Text(primaryLabel),
                const SizedBox(width: GraterTokens.sm),
                PhosphorIcon(PhosphorIconsRegular.arrowRight, size: 18),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _WelcomeStep extends StatelessWidget {
  const _WelcomeStep();

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Container(
          width: 48,
          height: 48,
          decoration: BoxDecoration(
            color: cs.secondaryContainer,
            borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
          ),
          alignment: Alignment.center,
          child: PhosphorIcon(
            PhosphorIconsFill.stack,
            size: 24,
            color: cs.onSecondaryContainer,
          ),
        ),
        const SizedBox(height: GraterTokens.lg),
        Text('Revise GATE CS by marks per hour', style: tt.headlineLarge),
        const SizedBox(height: GraterTokens.sm),
        Text(
          'grater schedules past GATE CS questions right before memory fades, '
          'and trains you to skip traps before they cost negative marks.',
          style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
        ),
        const SizedBox(height: GraterTokens.xl),
        for (var i = 0; i < _welcomeFeatures.length; i++) ...[
          if (i > 0) const Divider(height: 1),
          Padding(
            padding: const EdgeInsets.symmetric(vertical: GraterTokens.md),
            child: Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Container(
                  width: 36,
                  height: 36,
                  decoration: BoxDecoration(
                    color: cs.surfaceContainerHigh,
                    shape: BoxShape.circle,
                  ),
                  alignment: Alignment.center,
                  child: PhosphorIcon(
                    _welcomeFeatures[i].$1,
                    size: 18,
                    color: cs.primary,
                  ),
                ),
                const SizedBox(width: GraterTokens.md),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(_welcomeFeatures[i].$2, style: tt.titleSmall),
                      const SizedBox(height: GraterTokens.xs),
                      Text(_welcomeFeatures[i].$3, style: tt.bodySmall),
                    ],
                  ),
                ),
              ],
            ),
          ),
        ],
      ],
    );
  }
}

class _ScheduleStep extends StatelessWidget {
  final String? examDate;
  final int? daysRemaining;
  final int budget;
  final VoidCallback onPickExamDate;
  final ValueChanged<int> onBudgetChanged;

  const _ScheduleStep({
    required this.examDate,
    required this.daysRemaining,
    required this.budget,
    required this.onPickExamDate,
    required this.onBudgetChanged,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final days = daysRemaining;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('When is your exam?', style: tt.headlineLarge),
        const SizedBox(height: GraterTokens.sm),
        Text(
          'FSRS targets $_defaultTargetRetentionPct% retention automatically up to GATE CS exam day.',
          style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
        ),
        const SizedBox(height: GraterTokens.xl),
        Text('Target exam date', style: tt.titleSmall),
        const SizedBox(height: GraterTokens.sm),
        Material(
          color: cs.surfaceContainerLowest,
          borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
          child: InkWell(
            onTap: onPickExamDate,
            borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
            child: Container(
              padding: const EdgeInsets.symmetric(
                horizontal: GraterTokens.lg,
                vertical: GraterTokens.md,
              ),
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                border: Border.all(color: cs.outlineVariant),
              ),
              child: Row(
                children: [
                  PhosphorIcon(
                    PhosphorIconsRegular.calendarBlank,
                    size: 20,
                    color: cs.primary,
                  ),
                  const SizedBox(width: GraterTokens.md),
                  Expanded(
                    child: Text(
                      examDate ?? 'Choose exam date',
                      style:
                          (examDate != null
                                  ? GraterTokens.mono(size: 15)
                                  : tt.bodyMedium)
                              ?.copyWith(
                                color: examDate != null
                                    ? cs.onSurface
                                    : cs.onSurfaceVariant,
                              ),
                    ),
                  ),
                  PhosphorIcon(
                    PhosphorIconsRegular.caretRight,
                    size: 16,
                    color: cs.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (days != null) ...[
          const SizedBox(height: GraterTokens.sm),
          Container(
            padding: const EdgeInsets.symmetric(
              horizontal: GraterTokens.md,
              vertical: GraterTokens.sm,
            ),
            decoration: BoxDecoration(
              color: cs.surfaceContainerLow,
              borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
              border: Border.all(color: cs.outlineVariant),
            ),
            child: Row(
              mainAxisAlignment: MainAxisAlignment.spaceBetween,
              children: [
                Expanded(
                  child: Text(
                    days >= 0 ? '$days days remaining' : 'Exam date passed',
                    style: tt.bodySmall?.copyWith(
                      color: cs.onSurface,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                ),
                const SizedBox(width: GraterTokens.sm),
                const StatusBadge(label: '$_defaultTargetRetentionPct% FSRS'),
              ],
            ),
          ),
        ],
        const SizedBox(height: GraterTokens.xl),
        SizedBox(
          width: double.infinity,
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.xs,
            children: [
              Text('Daily time budget', style: tt.titleSmall),
              Text(
                '~${estimatedQuestionsPerDay(budget)} questions/day',
                style: GraterTokens.captionMono.copyWith(color: cs.primary),
              ),
            ],
          ),
        ),
        const SizedBox(height: GraterTokens.md),
        GraterSegmentedControl<int>(
          semanticLabel: 'Daily time budget',
          segments: [for (final m in kBudgetOptions) (m, '${m}m')],
          selected: budget,
          onChanged: onBudgetChanged,
        ),
        const SizedBox(height: GraterTokens.sm),
        Text(
          'You can adjust your daily target anytime from Settings.',
          style: tt.bodySmall,
        ),
      ],
    );
  }
}

class _FocusTopicsStep extends StatelessWidget {
  final Set<String> selected;
  final ValueChanged<String> onToggle;

  const _FocusTopicsStep({required this.selected, required this.onToggle});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Which subjects feel shaky?', style: tt.headlineLarge),
        const SizedBox(height: GraterTokens.sm),
        Text(
          "We'll weight your first sprint toward these. Optional—FSRS adapts "
          'from your answers either way.',
          style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
        ),
        const SizedBox(height: GraterTokens.lg),
        SizedBox(
          width: double.infinity,
          child: Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.xs,
            children: [
              Text(
                'GATE CS subjects',
                style: tt.labelMedium?.copyWith(color: cs.onSurfaceVariant),
              ),
              Text(
                '${selected.length} selected',
                style: GraterTokens.captionMono.copyWith(color: cs.primary),
              ),
            ],
          ),
        ),
        const SizedBox(height: GraterTokens.sm),
        LayoutBuilder(
          builder: (_, box) {
            final columns = box.maxWidth >= 560 ? 2 : 1;
            const gap = GraterTokens.sm;
            final cell = (box.maxWidth - gap * (columns - 1)) / columns;
            return Wrap(
              spacing: gap,
              runSpacing: gap,
              children: [
                for (final sub in kSubjectOptions)
                  SizedBox(
                    width: cell,
                    child: SubjectOptionCard(
                      selected: selected.contains(sub.$1),
                      title: sub.$2,
                      subtitle: sub.$3,
                      onTap: () => onToggle(sub.$1),
                    ),
                  ),
              ],
            );
          },
        ),
      ],
    );
  }
}

const _welcomeFeatures = [
  (
    PhosphorIconsRegular.clockClockwise,
    'FSRS decay scheduling',
    'Targets your retention window so high-weight topics stay fresh until exam day.',
  ),
  (
    PhosphorIconsRegular.shieldCheck,
    'Confidence-calibrated sprints',
    'Submit with Guess, 50-50, or Sure in one tap to spot reckless negative-mark habits.',
  ),
  (
    PhosphorIconsRegular.hardDrives,
    '100% offline & distraction-free',
    'Your entire GATE CS corpus and FSRS history live locally on your device.',
  ),
];
