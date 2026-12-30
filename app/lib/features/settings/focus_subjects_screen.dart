import 'dart:convert';

import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../core/app_constants.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

class FocusSubjectsScreen extends ConsumerStatefulWidget {
  const FocusSubjectsScreen({super.key});

  @override
  ConsumerState<FocusSubjectsScreen> createState() =>
      _FocusSubjectsScreenState();
}

class _FocusSubjectsScreenState extends ConsumerState<FocusSubjectsScreen> {
  static final Set<String> _validSubjectIds = {
    for (final s in kSubjectOptions) s.$1,
  };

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
      final selected = decodeFocusSubjects(
        map['focus_subjects'],
      ).where(_validSubjectIds.contains).toSet();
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
    final container = ProviderScope.containerOf(context, listen: false);
    try {
      await container
          .read(bridgeProvider)
          .setUserPref(
            key: 'focus_subjects',
            valJson: jsonEncode(_selected.toList()..sort()),
          );
      container.invalidate(userPrefsProvider);
      container.invalidate(dailyPlanProvider);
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
            ? Padding(
                padding: const EdgeInsets.all(GraterTokens.pageMargin),
                child: Center(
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
                ),
              )
            : ListView(
                padding: const EdgeInsets.all(GraterTokens.pageMargin),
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
