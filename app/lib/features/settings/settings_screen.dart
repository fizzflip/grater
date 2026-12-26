import 'dart:convert';
import 'dart:io';

import 'package:material_ui/material_ui.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:path_provider/path_provider.dart';
import 'package:phosphoricons_flutter/phosphoricons_flutter.dart';

import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

Future<void> showSettingsSheet(BuildContext context) {
  return Navigator.of(
    context,
  ).push<void>(MaterialPageRoute<void>(builder: (_) => const SettingsScreen()));
}

/// Full Settings screen copied from the Stitch design, including Focus Subjects.
class SettingsScreen extends ConsumerWidget {
  const SettingsScreen({super.key});

  Future<void> _pickExamDate(BuildContext context, WidgetRef ref) async {
    final now = DateTime.now();
    final picked = await showDatePicker(
      context: context,
      initialDate: DateTime(now.year, now.month, now.day + 47),
      firstDate: now,
      lastDate: DateTime(now.year + 2),
      helpText: 'Select your GATE 2027 exam date',
    );
    if (picked == null || !context.mounted) return;
    final iso =
        '${picked.year.toString().padLeft(4, '0')}-'
        '${picked.month.toString().padLeft(2, '0')}-'
        '${picked.day.toString().padLeft(2, '0')}';
    await ref.read(bridgeProvider).setExamDate(examDateIso: iso);
    if (!context.mounted) return;
    ref.invalidate(examDateProvider);
    ref.invalidate(dailyPlanProvider);
  }

  Future<void> _savePref(WidgetRef ref, String key, Object value) async {
    await ref
        .read(bridgeProvider)
        .setUserPref(key: key, valJson: jsonEncode(value));
    ref.invalidate(userPrefsProvider);
  }

  Future<void> _export(BuildContext context, WidgetRef ref) async {
    try {
      final json = await ref.read(bridgeProvider).exportUserData();
      final dir = await getApplicationDocumentsDirectory();
      final ts = DateTime.now().toIso8601String().replaceAll(':', '-');
      final file = File('${dir.path}/grater-backup-$ts.json');
      await file.writeAsString(json, flush: true);
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('Saved backup to ${file.path}')));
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
    await ref.read(bridgeProvider).resetProgress();
    ref.invalidate(mistakesProvider);
    ref.invalidate(sprintHistoryProvider);
    ref.invalidate(diagnosticsProvider);
    ref.invalidate(dailyPlanProvider);
    ref.invalidate(examDateProvider);
    ref.invalidate(userPrefsProvider);
    if (context.mounted) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(const SnackBar(content: Text('Saved')));
    }
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tt = Theme.of(context).textTheme;
    final budget = ref.watch(budgetMinsProvider);
    final examAsync = ref.watch(examDateProvider);
    final examIso = examAsync.value;
    final themeMode = ref.watch(themeModeProvider);
    final stopwatch = ref.watch(showStopwatchProvider);
    final haptics = ref.watch(hapticsEnabledProvider);
    final sound = ref.watch(soundEnabledProvider);
    final prefsAsync = ref.watch(userPrefsProvider);
    final focusSubjects = <String>[];
    final rawFocus = prefsAsync.value?['focus_subjects'];
    if (rawFocus != null) {
      try {
        for (final s in jsonDecode(rawFocus) as List<dynamic>) {
          focusSubjects.add(s.toString());
        }
      } catch (_) {}
    }

    return Scaffold(
      appBar: AppBar(
        leading: IconButton(
          tooltip: 'Back',
          icon: PhosphorIcon(PhosphorIconsFill.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: const Text('Settings'),
      ),
      body: ResponsiveColumn(
        maxWidth: 720,
        child: ListView(
          children: [
            const SizedBox(height: GraterTokens.lg),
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
                        PhosphorIconsFill.caretRight,
                        size: 18,
                      ),
                      onTap: () => _pickExamDate(context, ref),
                    ),
                  ),
                  const Divider(),
                  Padding(
                    padding: const EdgeInsets.only(bottom: GraterTokens.sm),
                    child: Text(
                      'Daily time budget · ~${(budget / 5).round()} questions/day',
                      style: tt.titleSmall,
                    ),
                  ),
                  Wrap(
                    spacing: GraterTokens.sm,
                    children: [
                      for (final m in const [30, 60, 90, 120])
                        ChoiceChip(
                          label: Text('${m}m'),
                          selected: budget == m,
                          onSelected: (_) {
                            ref.read(budgetMinsProvider.notifier).set(m);
                            _savePref(ref, 'budget_mins', m);
                          },
                        ),
                    ],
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
                        PhosphorIconsFill.caretRight,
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
                        _savePref(ref, 'show_stopwatch', v);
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
                        _savePref(ref, 'haptics_enabled', v);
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
                        _savePref(ref, 'sound_enabled', v);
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
                  Wrap(
                    spacing: GraterTokens.sm,
                    children: [
                      for (final entry in const [
                        (ThemeMode.system, 'System'),
                        (ThemeMode.light, 'Light'),
                        (ThemeMode.dark, 'Dark'),
                      ])
                        ChoiceChip(
                          label: Text(entry.$2),
                          selected: themeMode == entry.$1,
                          onSelected: (_) {
                            ref.read(themeModeProvider.notifier).set(entry.$1);
                            _savePref(ref, 'theme_mode', entry.$1.name);
                          },
                        ),
                    ],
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
                              '1991–2026 · 3,406 questions · 135 MB',
                              style: tt.bodySmall,
                            ),
                          ],
                        ),
                      ),
                      const StatusBadge(label: 'READY'),
                    ],
                  ),
                  const Divider(height: GraterTokens.lg),
                  Text('Study backup', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    'Save FSRS intervals & error tags locally',
                    style: tt.bodySmall,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  OutlinedButton.icon(
                    onPressed: () => _export(context, ref),
                    icon: PhosphorIcon(
                      PhosphorIconsFill.downloadSimple,
                      size: 18,
                    ),
                    label: const Text('Export JSON'),
                  ),
                  const Divider(height: GraterTokens.lg),
                  Text('Reset local history', style: tt.titleSmall),
                  const SizedBox(height: GraterTokens.xs),
                  Text(
                    'Keeps the offline question corpus intact',
                    style: tt.bodySmall,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  OutlinedButton.icon(
                    onPressed: () => _confirmReset(context, ref),
                    icon: PhosphorIcon(PhosphorIconsFill.trash, size: 18),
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

const _subjectOptions = [
  ('coa', 'COA', 'Cache, pipelining, ISA'),
  ('os', 'Operating Systems', 'Sync, deadlocks, paging'),
  ('algo', 'Algorithms', 'DP, graphs, recurrences'),
  ('dbms', 'DBMS', 'SQL, B+ trees, serializability'),
  ('cn', 'Computer Networks', 'TCP, routing, subnetting'),
  ('toc', 'TOC & Compilers', 'DFA, decidability, parsing'),
  ('ds', 'Data Structures', 'Trees, heaps, hashing'),
  ('em', 'Discrete Math', 'Logic, combinatorics, groups'),
];

class FocusSubjectsScreen extends ConsumerStatefulWidget {
  const FocusSubjectsScreen({super.key});

  @override
  ConsumerState<FocusSubjectsScreen> createState() =>
      _FocusSubjectsScreenState();
}

class _FocusSubjectsScreenState extends ConsumerState<FocusSubjectsScreen> {
  Set<String> _selected = <String>{};
  bool _loaded = false;

  Future<void> _loadSubjects() async {
    final async = ref.read(userPrefsProvider);
    final map = async.hasValue
        ? async.value!
        : await ref.read(userPrefsProvider.future);
    final raw = map['focus_subjects'];
    final selected = <String>{};
    if (raw != null) {
      try {
        for (final s in jsonDecode(raw) as List<dynamic>) {
          selected.add(s.toString());
        }
      } catch (_) {}
    }
    if (!mounted) return;
    setState(() {
      _selected = selected;
      _loaded = true;
    });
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
          icon: PhosphorIcon(PhosphorIconsFill.arrowLeft, size: 20),
          onPressed: () => Navigator.pop(context),
        ),
        title: const Text('Focus subjects'),
      ),
      body: ResponsiveColumn(
        maxWidth: 720,
        child: ListView(
          children: [
            const SizedBox(height: GraterTokens.lg),
            Text(
              'GATE CS subjects · ${_selected.length} selected',
              style: tt.titleSmall,
            ),
            const SizedBox(height: GraterTokens.md),
            for (final s in _subjectOptions)
              GraterCard(
                padding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.lg,
                  vertical: GraterTokens.sm,
                ),
                onTap: () => setState(() {
                  if (_selected.contains(s.$1)) {
                    _selected.remove(s.$1);
                  } else {
                    _selected.add(s.$1);
                  }
                }),
                child: Row(
                  children: [
                    Checkbox(
                      value: _selected.contains(s.$1),
                      onChanged: (_) => setState(() {
                        if (_selected.contains(s.$1)) {
                          _selected.remove(s.$1);
                        } else {
                          _selected.add(s.$1);
                        }
                      }),
                    ),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(s.$2, style: tt.titleSmall),
                          Text(s.$3, style: tt.bodySmall),
                        ],
                      ),
                    ),
                    if (_selected.contains(s.$1))
                      PhosphorIcon(
                        PhosphorIconsFill.checkCircle,
                        size: 20,
                        color: cs.primary,
                      ),
                  ],
                ),
              ),
            const SizedBox(height: GraterTokens.lg),
            FilledButton(
              onPressed: !_loaded
                  ? null
                  : () async {
                      await ref
                          .read(bridgeProvider)
                          .setUserPref(
                            key: 'focus_subjects',
                            valJson: jsonEncode(_selected.toList()..sort()),
                          );
                      ref.invalidate(userPrefsProvider);
                      if (context.mounted) Navigator.pop(context);
                    },
              child: const Text('Save subjects'),
            ),
            const SizedBox(height: GraterTokens.section),
          ],
        ),
      ),
    );
  }
}
