import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/app_constants.dart';
import '../../core/formatters.dart';
import '../../platform/platform_services.dart';
import '../../state/providers.dart';
import '../../state/sprint_launcher.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/exam_date_picker.dart';
import '../../widgets/grater_widgets.dart';
import 'focus_subjects_screen.dart';

Future<void> showSettingsSheet(BuildContext context) {
  return Navigator.of(
    context,
  ).push<void>(MaterialPageRoute<void>(builder: (_) => const SettingsScreen()));
}

/// Full Settings screen matching the Stitch HTML spec while preserving real
/// corpus stats (61.3 MB / 58.5 MiB split pack) and enabled Dark theme mode.
class SettingsScreen extends ConsumerStatefulWidget {
  const SettingsScreen({super.key});

  @override
  ConsumerState<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends ConsumerState<SettingsScreen> {
  bool _busyExport = false;
  bool _busyImport = false;
  bool _busyReset = false;

  Future<void> _savePref(
    String key,
    Object value, {
    required VoidCallback rollback,
  }) async {
    final container = ProviderScope.containerOf(context, listen: false);
    final bridge = container.read(bridgeProvider);
    try {
      await bridge.setUserPref(key: key, valJson: jsonEncode(value));
      container.invalidate(userPrefsProvider);
    } catch (e) {
      rollback();
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Failed to save setting: $e')));
    }
  }

  void _syncPrefsAndInvalidateAfterChange(
    ProviderContainer container,
    Map<String, String> prefs,
  ) {
    final budget = int.tryParse(prefs['budget_mins'] ?? '') ?? 60;
    container.read(budgetMinsProvider.notifier).set(budget);
    container
        .read(themeModeProvider.notifier)
        .set(parseThemeModePref(prefs['theme_mode']));
    container
        .read(showStopwatchProvider.notifier)
        .set(prefs['show_stopwatch'] != 'false');
    container
        .read(hapticsEnabledProvider.notifier)
        .set(prefs['haptics_enabled'] != 'false');
    container
        .read(soundEnabledProvider.notifier)
        .set(prefs['sound_enabled'] == 'true');
    container.read(mistakeTagFilterProvider.notifier).set(null);
    container.read(mistakeDueOnlyProvider.notifier).set(false);
    container.read(dirtyTabsProvider.notifier).clear();
    clearSprintStateForContainer(container);
    container.invalidate(allMistakesProvider);
    container.invalidate(dueMistakesProvider);
    container.invalidate(sprintHistoryProvider);
    container.invalidate(diagnosticsProvider);
    container.invalidate(syllabusProgressProvider);
    container.invalidate(checkpointsProvider);
    container.invalidate(savedQuestionsProvider);
    container.invalidate(dailyPlanProvider);
    container.invalidate(examDateProvider);
    container.invalidate(userPrefsProvider);
  }

  Future<void> _export() async {
    if (_busyExport || _busyImport || _busyReset) return;
    final container = ProviderScope.containerOf(context, listen: false);
    final bridge = container.read(bridgeProvider);
    final storage = container.read(platformServicesProvider).backupStorage;
    setState(() => _busyExport = true);
    String? tempPath;
    try {
      final ts = DateTime.now().toIso8601String().replaceAll(':', '-');
      final fileName = 'grater-backup-$ts.json';
      tempPath = await storage.createTempExportPath(fileName: fileName);
      await bridge.exportUserDataToFile(destPath: tempPath);
      if (!mounted) return;
      final savedPath = await storage.saveBackupFile(
        fileName: fileName,
        sourcePath: tempPath,
      );
      if (savedPath == null || !mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('Saved backup to $savedPath')));
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Export failed: $e')));
      }
    } finally {
      if (tempPath != null) {
        await storage.deleteTempFile(tempPath);
      }
      if (mounted) setState(() => _busyExport = false);
    }
  }

  Future<void> _import() async {
    if (_busyExport || _busyImport || _busyReset) return;
    final container = ProviderScope.containerOf(context, listen: false);
    final bridge = container.read(bridgeProvider);
    final storage = container.read(platformServicesProvider).backupStorage;
    final replaceExisting = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Import JSON backup?'),
        content: const Text(
          'Merge combines the backup event log with local history safely '
          '(recommended; duplicates are skipped). Replace clears local history '
          'and restores the backup verbatim.',
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(ctx),
            child: const Text('Cancel'),
          ),
          OutlinedButton(
            onPressed: () => Navigator.pop(ctx, true),
            child: const Text('Replace all'),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(ctx, false),
            child: const Text('Merge'),
          ),
        ],
      ),
    );
    if (replaceExisting == null || !mounted) return;
    setState(() => _busyImport = true);
    PickedBackupFile? picked;
    try {
      picked = await storage.pickBackupFile();
      if (picked == null) return;
      final summary = await bridge.importUserDataFromFile(
        sourcePath: picked.path,
        replaceExisting: replaceExisting,
      );
      Map<String, String> prefMap;
      try {
        final rows = await bridge.getUserPrefs();
        prefMap = {for (final row in rows) row.key: row.valJson};
      } catch (e) {
        container.invalidate(userPrefsProvider);
        if (mounted) {
          ScaffoldMessenger.of(context).showSnackBar(
            SnackBar(
              content: Text(
                'Backup imported, but failed to reload preferences: $e',
              ),
            ),
          );
        }
        return;
      }
      _syncPrefsAndInvalidateAfterChange(container, prefMap);
      if (!mounted) return;
      final msg = summary.replacedExisting
          ? 'Restored ${summary.importedEvents} events'
          : 'Merged ${summary.importedEvents} events (${summary.skippedDuplicates} duplicates skipped)';
      ScaffoldMessenger.of(context).showSnackBar(SnackBar(content: Text(msg)));
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Import failed: $e')));
      }
    } finally {
      if (picked != null && picked.isTemp) {
        await storage.deleteTempFile(picked.path);
      }
      if (mounted) setState(() => _busyImport = false);
    }
  }

  Future<void> _confirmReset() async {
    if (_busyExport || _busyImport || _busyReset) return;
    final container = ProviderScope.containerOf(context, listen: false);
    final bridge = container.read(bridgeProvider);
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (ctx) => AlertDialog(
        title: const Text('Clear FSRS progress?'),
        content: const Text(
          'This resets all review intervals, mistake tags, bookmarks, notes, '
          'and checkpoints. Your offline GATE CS question corpus will stay intact.',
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
    if (confirmed != true || !mounted) return;
    setState(() => _busyReset = true);
    try {
      await bridge.resetProgress();
      // Keep in-memory settings in sync with wiped user_prefs even if popped mid-reset.
      _syncPrefsAndInvalidateAfterChange(container, const {});
      if (!mounted) return;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(const SnackBar(content: Text('Progress cleared')));
    } catch (e) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Reset failed: $e')));
      }
    } finally {
      if (mounted) setState(() => _busyReset = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final budget = ref.watch(budgetMinsProvider);
    final examIso = ref.watch(examDateProvider.select((a) => a.value));
    final targetRetention = ref.watch(
      dailyPlanProvider.select((a) => a.value?.targetRetention ?? 0.9),
    );
    final themeMode = ref.watch(themeModeProvider);
    final stopwatch = ref.watch(showStopwatchProvider);
    final haptics = ref.watch(hapticsEnabledProvider);
    final sound = ref.watch(soundEnabledProvider);
    final focusSubjects = ref.watch(focusSubjectsProvider);
    final dataBusy = _busyExport || _busyImport || _busyReset;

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
          padding: EdgeInsets.fromLTRB(
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.section + MediaQuery.paddingOf(context).bottom,
          ),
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
                            : '$examIso · ${(targetRetention * 100).round()}% FSRS',
                        style: tt.bodySmall,
                      ),
                      trailing: PhosphorIcon(
                        PhosphorIconsRegular.caretRight,
                        size: 18,
                      ),
                      onTap: () => pickAndSaveGateExamDate(
                        context,
                        ref,
                        currentExamIso: examIso,
                      ),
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
                            '~${estimatedQuestionsPerDay(budget)} questions/day',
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
                      final prev = ref.read(budgetMinsProvider);
                      ref.read(budgetMinsProvider.notifier).set(m);
                      _savePref(
                        'budget_mins',
                        m,
                        rollback: () =>
                            ref.read(budgetMinsProvider.notifier).set(prev),
                      );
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
                        final prev = ref.read(showStopwatchProvider);
                        ref.read(showStopwatchProvider.notifier).set(v);
                        _savePref(
                          'show_stopwatch',
                          v,
                          rollback: () => ref
                              .read(showStopwatchProvider.notifier)
                              .set(prev),
                        );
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
                        final prev = ref.read(hapticsEnabledProvider);
                        ref.read(hapticsEnabledProvider.notifier).set(v);
                        _savePref(
                          'haptics_enabled',
                          v,
                          rollback: () => ref
                              .read(hapticsEnabledProvider.notifier)
                              .set(prev),
                        );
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
                        final prev = ref.read(soundEnabledProvider);
                        ref.read(soundEnabledProvider.notifier).set(v);
                        _savePref(
                          'sound_enabled',
                          v,
                          rollback: () =>
                              ref.read(soundEnabledProvider.notifier).set(prev),
                        );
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
                      final prev = ref.read(themeModeProvider);
                      ref.read(themeModeProvider.notifier).set(mode);
                      _savePref(
                        'theme_mode',
                        mode.name,
                        rollback: () =>
                            ref.read(themeModeProvider.notifier).set(prev),
                      );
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
                            Text(kCorpusSummaryLabel, style: tt.bodySmall),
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
                  Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text('Study backup', style: tt.titleSmall),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        'Lossless v4 backup of your event log, FSRS intervals & notes',
                        style: tt.bodySmall,
                      ),
                      const SizedBox(height: GraterTokens.sm),
                      Wrap(
                        spacing: GraterTokens.sm,
                        runSpacing: GraterTokens.sm,
                        children: [
                          OutlinedButton.icon(
                            onPressed: dataBusy ? null : _export,
                            icon: PhosphorIcon(
                              PhosphorIconsRegular.downloadSimple,
                              size: 18,
                            ),
                            label: Text(
                              _busyExport ? 'Exporting…' : 'Export JSON',
                            ),
                          ),
                          OutlinedButton.icon(
                            onPressed: dataBusy ? null : _import,
                            icon: PhosphorIcon(
                              PhosphorIconsRegular.arrowsClockwise,
                              size: 18,
                            ),
                            label: Text(
                              _busyImport ? 'Importing…' : 'Import JSON',
                            ),
                          ),
                        ],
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
                    onPressed: dataBusy ? null : _confirmReset,
                    style: FilledButton.styleFrom(
                      backgroundColor: cs.errorContainer,
                      foregroundColor: cs.onErrorContainer,
                    ),
                    icon: PhosphorIcon(PhosphorIconsRegular.trash, size: 16),
                    label: Text(_busyReset ? 'Resetting…' : 'Reset'),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
