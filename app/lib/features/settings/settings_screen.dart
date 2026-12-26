import 'dart:convert';

import 'package:flutter/foundation.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

Future<void> showSettingsSheet(BuildContext context) {
  return Navigator.of(
    context,
  ).push<void>(MaterialPageRoute<void>(builder: (_) => const SettingsScreen()));
}

/// Full Settings screen matching the Stitch HTML spec while preserving real
/// corpus stats (140.5 MB / 134 MiB) and enabled Dark theme mode.
class SettingsScreen extends ConsumerWidget {
  const SettingsScreen({super.key});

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

  Future<void> _savePref(
    BuildContext context,
    WidgetRef ref,
    String key,
    Object value,
  ) async {
    try {
      await ref
          .read(bridgeProvider)
          .setUserPref(key: key, valJson: jsonEncode(value));
      ref.invalidate(userPrefsProvider);
      if (key == 'budget_mins') {
        ref.invalidate(dailyPlanProvider);
      }
    } catch (e) {
      if (!context.mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Failed to save setting: $e')));
    }
  }

  Future<void> _export(BuildContext context, WidgetRef ref) async {
    try {
      final json = await ref.read(bridgeProvider).exportUserData();
      final ts = DateTime.now().toIso8601String().replaceAll(':', '-');
      final savedPath = await ref
          .read(platformServicesProvider)
          .backupStorage
          .saveJsonBackup(fileName: 'grater-backup-$ts.json', json: json);
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Saved backup to $savedPath')));
      }
    } catch (e) {
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Export failed: $e')));
      }
    }
  }

  Future<void> _confirmReset(BuildContext context, WidgetRef ref) async {
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Clear FSRS progress?'),
        content: const Text(
          'This resets all review intervals, streaks, and mistake tags. Your '
          'offline GATE CS question corpus will stay intact.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Cancel'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Clear progress'),
          ),
        ],
      ),
    );
    if (confirmed != true || !context.mounted) return;
    try {
      await ref.read(bridgeProvider).resetProgress();
      // Keep in-memory settings in sync with wiped user_prefs.
      ref.read(budgetMinsProvider.notifier).set(60);
      ref.read(themeModeProvider.notifier).set(ThemeMode.system);
      ref.read(showStopwatchProvider.notifier).set(true);
      ref.read(hapticsEnabledProvider.notifier).set(true);
      ref.read(soundEnabledProvider.notifier).set(false);
      ref.read(mistakeTagFilterProvider.notifier).set(null);
      clearSprintState(ref);
      ref.invalidate(allMistakesProvider);
      ref.invalidate(sprintHistoryProvider);
      ref.invalidate(diagnosticsProvider);
      ref.invalidate(dailyPlanProvider);
      ref.invalidate(examDateProvider);
      ref.invalidate(userPrefsProvider);
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(const SnackBar(content: Text('Progress cleared')));
      }
    } catch (e) {
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Reset failed: $e')));
      }
    }
  }

  List<String> _decodeFocusSubjects(String? rawFocus) {
    if (rawFocus == null || rawFocus.isEmpty) return const [];
    try {
      final decoded = jsonDecode(rawFocus);
      if (decoded is List) {
        return [for (final s in decoded) s.toString()];
      }
    } catch (e) {
      if (kDebugMode) {
        debugPrint('Failed to parse focus_subjects pref: $e');
      }
    }
    return const [];
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final budget = ref.watch(budgetMinsProvider);
    final examAsync = ref.watch(examDateProvider);
    final examIso = examAsync.value;
    final themeMode = ref.watch(themeModeProvider);
    final stopwatch = ref.watch(showStopwatchProvider);
    final haptics = ref.watch(hapticsEnabledProvider);
    final sound = ref.watch(soundEnabledProvider);
    final prefsAsync = ref.watch(userPrefsProvider);
    final focusSubjects = _decodeFocusSubjects(
      prefsAsync.value?['focus_subjects'],
    );

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: Text('Settings', style: tt.headlineMedium),
      ),
      body: ResponsiveColumn(
        maxWidth: 720,
        child: ListView(
          children: [
            const SizedBox(height: GraterTokens.sm),
            Text('Study & FSRS', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Material(
                    color: Colors.transparent,
                    child: ListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Target exam date'),
                      subtitle: Text(
                        examIso == null
                            ? 'Not set · 90% FSRS'
                            : '$examIso · ${((ref.watch(dailyPlanProvider).value?.targetRetention ?? 0.9) * 100).round()}% FSRS',
                        style: tt.bodySmall,
                      ),
                      trailing: PhosphorIcon(
                        PhosphorIconsRegular.caretRight,
                        size: 18,
                      ),
                      onTap: () => _pickExamDate(context, ref, examIso),
                    ),
                  ),
                  const Divider(),
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      vertical: GraterTokens.sm,
                    ),
                    child: SizedBox(
                      width: double.infinity,
                      child: Wrap(
                        alignment: WrapAlignment.spaceBetween,
                        crossAxisAlignment: WrapCrossAlignment.center,
                        spacing: GraterTokens.sm,
                        runSpacing: GraterTokens.xs,
                        children: [
                          Text('Daily time budget', style: tt.titleSmall),
                          Text(
                            '~${(budget / 5).round()} questions/day',
                            style: GraterTokens.captionMono.copyWith(
                              color: cs.primary,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                  GraterSegmentedControl<int>(
                    semanticLabel: 'Daily time budget',
                    segments: [for (final m in kBudgetOptions) (m, '${m}m')],
                    selected: budget,
                    onChanged: (m) {
                      ref.read(budgetMinsProvider.notifier).set(m);
                      _savePref(context, ref, 'budget_mins', m);
                    },
                  ),
                  const Divider(height: GraterTokens.xl),
                  Material(
                    color: Colors.transparent,
                    child: ListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Focus subjects'),
                      subtitle: Text(
                        focusSubjects.isEmpty
                            ? 'None selected'
                            : focusSubjects.join(', ').toUpperCase(),
                        style: tt.bodySmall,
                      ),
                      trailing: PhosphorIcon(
                        PhosphorIconsRegular.caretRight,
                        size: 18,
                      ),
                      onTap: () => Navigator.of(context).push<void>(
                        MaterialPageRoute<void>(
                          builder: (_) => const FocusSubjectsScreen(),
                        ),
                      ),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Sprint behavior', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              padding: const EdgeInsets.symmetric(horizontal: GraterTokens.lg),
              child: Column(
                children: [
                  Material(
                    color: Colors.transparent,
                    child: SwitchListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Show question stopwatch'),
                      subtitle: const Text(
                        'Tracks time spent per item in Sprint',
                      ),
                      value: stopwatch,
                      onChanged: (v) {
                        ref.read(showStopwatchProvider.notifier).set(v);
                        _savePref(context, ref, 'show_stopwatch', v);
                      },
                    ),
                  ),
                  const Divider(height: 1),
                  Material(
                    color: Colors.transparent,
                    child: SwitchListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Haptic feedback'),
                      subtitle: const Text(
                        'Subtle tap on option and confidence submit',
                      ),
                      value: haptics,
                      onChanged: (v) {
                        ref.read(hapticsEnabledProvider.notifier).set(v);
                        _savePref(context, ref, 'haptics_enabled', v);
                      },
                    ),
                  ),
                  const Divider(height: 1),
                  Material(
                    color: Colors.transparent,
                    child: SwitchListTile(
                      contentPadding: EdgeInsets.zero,
                      title: const Text('Sound effects'),
                      subtitle: const Text('Off by default for quiet study'),
                      value: sound,
                      onChanged: (v) {
                        ref.read(soundEnabledProvider.notifier).set(v);
                        _savePref(context, ref, 'sound_enabled', v);
                      },
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Appearance', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text('Theme', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.sm),
                  GraterSegmentedControl<ThemeMode>(
                    semanticLabel: 'Theme mode',
                    segments: const [
                      (ThemeMode.system, 'System'),
                      (ThemeMode.light, 'Light'),
                      (ThemeMode.dark, 'Dark'),
                    ],
                    selected: themeMode,
                    onChanged: (mode) {
                      ref.read(themeModeProvider.notifier).set(mode);
                      _savePref(context, ref, 'theme_mode', mode.name);
                    },
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            Text('Local data & corpus', style: tt.titleMedium),
            const SizedBox(height: GraterTokens.sm),
            GraterCard(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Row(
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              'Offline GATE CS corpus',
                              style: tt.titleSmall,
                            ),
                            const SizedBox(height: GraterTokens.xs),
                            Text(
                              '1991–2026 · 3,406 questions · 140.5 MB (134 MiB)',
                              style: tt.bodySmall,
                            ),
                          ],
                        ),
                      ),
                      StatusBadge(
                        label: 'READY',
                        background: GraterTokens.successContainer(dark),
                        foreground: GraterTokens.onSuccessContainer(dark),
                      ),
                    ],
                  ),
                  const Divider(height: GraterTokens.lg),
                  Row(
                    children: [
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text('Study backup', style: tt.titleSmall),
                            const SizedBox(height: GraterTokens.xs),
                            Text(
                              'Save FSRS intervals & error tags locally',
                              style: tt.bodySmall,
                            ),
                          ],
                        ),
                      ),
                      const SizedBox(width: GraterTokens.md),
                      OutlinedButton.icon(
                        onPressed: () => _export(context, ref),
                        icon: PhosphorIcon(
                          PhosphorIconsRegular.downloadSimple,
                          size: 18,
                        ),
                        label: const Text('Export JSON'),
                      ),
                    ],
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            // Isolated destructive reset section
            GraterCard(
              surfaceColor: cs.errorContainer.withValues(alpha: 0.4),
              border: Border.all(color: cs.error.withValues(alpha: 0.3)),
              child: Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          'Reset local history',
                          style: tt.titleSmall?.copyWith(color: cs.error),
                        ),
                        const SizedBox(height: GraterTokens.xs),
                        Text(
                          'Clears FSRS history & tags; keeps the offline corpus intact.',
                          style: tt.bodySmall,
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: GraterTokens.md),
                  FilledButton.icon(
                    onPressed: () => _confirmReset(context, ref),
                    style: FilledButton.styleFrom(
                      backgroundColor: cs.errorContainer,
                      foregroundColor: cs.onErrorContainer,
                    ),
                    icon: PhosphorIcon(PhosphorIconsRegular.trash, size: 16),
                    label: const Text('Reset'),
                  ),
                ],
              ),
            ),
            const SizedBox(height: GraterTokens.section),
          ],
        ),
      ),
    );
  }
}

class FocusSubjectsScreen extends ConsumerStatefulWidget {
  const FocusSubjectsScreen({super.key});

  @override
  ConsumerState<FocusSubjectsScreen> createState() =>
      _FocusSubjectsScreenState();
}

class _FocusSubjectsScreenState extends ConsumerState<FocusSubjectsScreen> {
  Set<String> _selected = <String>{};
  bool _loaded = false;
  bool _saving = false;
  String? _loadError;

  Future<void> _loadSubjects() async {
    setState(() => _loadError = null);
    try {
      final async = ref.read(userPrefsProvider);
      final map = async.hasValue
          ? async.value!
          : await ref.read(userPrefsProvider.future);
      final raw = map['focus_subjects'];
      final selected = <String>{};
      if (raw != null && raw.isNotEmpty) {
        try {
          final decoded = jsonDecode(raw);
          if (decoded is List) {
            for (final s in decoded) {
              selected.add(s.toString());
            }
          }
        } catch (e) {
          if (kDebugMode) {
            debugPrint('Failed to parse focus_subjects in editor: $e');
          }
        }
      }
      if (!mounted) return;
      setState(() {
        _selected = selected;
        _loaded = true;
      });
    } catch (e) {
      if (!mounted) return;
      setState(() => _loadError = '$e');
    }
  }

  Future<void> _save() async {
    if (!_loaded || _saving) return;
    setState(() => _saving = true);
    try {
      await ref
          .read(bridgeProvider)
          .setUserPref(
            key: 'focus_subjects',
            valJson: jsonEncode(_selected.toList()..sort()),
          );
      ref.invalidate(userPrefsProvider);
      ref.invalidate(dailyPlanProvider);
      if (mounted) Navigator.pop(context);
    } catch (e) {
      if (!mounted) return;
      setState(() => _saving = false);
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Failed to save subjects: $e')));
    }
  }

  @override
  void initState() {
    super.initState();
    _loadSubjects();
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back to Settings',
          icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: Text('Focus subjects', style: tt.headlineMedium),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
            child: Center(
              child: Text(
                '${_selected.length} selected',
                style: GraterTokens.captionMono.copyWith(color: cs.primary),
              ),
            ),
          ),
        ],
      ),
      body: ResponsiveColumn(
        maxWidth: 720,
        child: _loadError != null
            ? Center(
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Text('Could not load saved subjects: $_loadError'),
                    const SizedBox(height: GraterTokens.md),
                    FilledButton(
                      onPressed: () {
                        ref.invalidate(userPrefsProvider);
                        _loadSubjects();
                      },
                      child: const Text('Retry'),
                    ),
                  ],
                ),
              )
            : ListView(
                children: [
                  Text(
                    'Selected domains receive a gentle 1.15× priority boost in your daily ROI queue.',
                    style: tt.bodySmall,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  for (final s in kSubjectOptions) ...[
                    SubjectOptionCard(
                      selected: _selected.contains(s.$1),
                      title: s.$2,
                      subtitle: s.$3,
                      onTap: () => setState(() {
                        if (_selected.contains(s.$1)) {
                          _selected.remove(s.$1);
                        } else {
                          _selected.add(s.$1);
                        }
                      }),
                    ),
                    const SizedBox(height: GraterTokens.sm),
                  ],
                  const SizedBox(height: GraterTokens.md),
                ],
              ),
      ),
      bottomNavigationBar: _loadError != null
          ? null
          : GraterBottomActionBar(
              maxWidth: 720,
              child: SizedBox(
                width: double.infinity,
                child: FilledButton.icon(
                  onPressed: (!_loaded || _saving) ? null : _save,
                  icon: PhosphorIcon(PhosphorIconsRegular.check, size: 18),
                  label: const Text('Save focus subjects'),
                ),
              ),
            ),
    );
  }
}
