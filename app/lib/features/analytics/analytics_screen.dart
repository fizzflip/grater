import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/sprint_dialogs.dart';
import '../mistakes_history/mistakes_history_screen.dart';
import '../syllabus/syllabus_screen.dart';
import 'analytics_sections.dart';

class _CheckpointLabelDialog extends StatefulWidget {
  const _CheckpointLabelDialog();

  @override
  State<_CheckpointLabelDialog> createState() => _CheckpointLabelDialogState();
}

class _CheckpointLabelDialogState extends State<_CheckpointLabelDialog> {
  final TextEditingController _ctrl = TextEditingController();

  @override
  void dispose() {
    _ctrl.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return AlertDialog(
      title: const Text('Save checkpoint'),
      content: TextField(
        controller: _ctrl,
        autofocus: true,
        maxLength: 64,
        decoration: const InputDecoration(
          labelText: 'Checkpoint label',
          hintText: 'e.g. Week 2 mock check',
        ),
        onSubmitted: (v) => Navigator.pop(context, v),
      ),
      actions: [
        TextButton(
          onPressed: () => Navigator.pop(context),
          child: const Text('Cancel'),
        ),
        FilledButton(
          onPressed: () => Navigator.pop(context, _ctrl.text),
          child: const Text('Save'),
        ),
      ],
    );
  }
}

class AnalyticsScreen extends ConsumerStatefulWidget {
  const AnalyticsScreen({super.key});

  @override
  ConsumerState<AnalyticsScreen> createState() => _AnalyticsScreenState();
}

class _AnalyticsScreenState extends ConsumerState<AnalyticsScreen> {
  bool _savingCheckpoint = false;
  bool _startingDrill = false;

  Future<void> _launchTopicDrill(BuildContext context, String topicId) {
    final titles = ref.read(topicTitlesProvider).value ?? const {};
    return launchTopicDrillWithFeedback(
      context,
      ref,
      topicId: topicId,
      topicTitle: titles[topicId] ?? topicId,
      originTab: 3,
    );
  }

  Future<String?> _promptCheckpointLabel(BuildContext context) {
    return showDialog<String>(
      context: context,
      builder: (_) => const _CheckpointLabelDialog(),
    );
  }

  Future<void> _saveCheckpoint(BuildContext context) async {
    if (_savingCheckpoint) return;
    final label = await _promptCheckpointLabel(context);
    if (label == null || !context.mounted) return;
    final container = ProviderScope.containerOf(context, listen: false);
    setState(() => _savingCheckpoint = true);
    try {
      await container
          .read(bridgeProvider)
          .saveCheckpoint(
            label: label.trim().isEmpty ? 'Checkpoint' : label.trim(),
          );
      container.invalidate(checkpointsProvider);
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(const SnackBar(content: Text('Checkpoint saved')));
      }
    } catch (e) {
      if (context.mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text('Could not save checkpoint: $e')),
        );
      }
    } finally {
      if (mounted) setState(() => _savingCheckpoint = false);
    }
  }

  Future<void> _startDetoxOrCheckpointDrill(BuildContext context) async {
    if (_startingDrill) return;
    setState(() => _startingDrill = true);
    try {
      final ids = await ref
          .read(bridgeProvider)
          .getCheckpointDrillIds(limit: 10);
      if (!context.mounted) return;
      if (ids.isEmpty) {
        ScaffoldMessenger.of(context).showSnackBar(
          const SnackBar(
            content: Text('No due or weak questions available for drill'),
          ),
        );
        return;
      }
      await launchSprintQueueWithDialog(
        context,
        ref,
        questionIds: ids,
        mode: 'DETOX',
        originTab: 3,
      );
    } catch (e) {
      if (!context.mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text('Could not build checkpoint drill: $e')),
      );
    } finally {
      if (mounted) setState(() => _startingDrill = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tt = Theme.of(context).textTheme;
    final days = ref.watch(diagnosticsWindowProvider);
    final dashAsync = ref.watch(diagnosticsProvider);
    final syllabusAsync = ref.watch(syllabusProgressProvider);
    final checkpointsAsync = ref.watch(checkpointsProvider);
    final syllabus = syllabusAsync.value ?? const [];
    final checkpoints = checkpointsAsync.value ?? const [];
    final activeTopics = syllabus.where((t) => !t.deprecated2027).toList();
    final masteredTopics = activeTopics.where((t) => t.mastered).length;
    final seenTopics = activeTopics.where((t) => t.seenN > 0).length;
    final titles = ref.watch(
      topicTitlesProvider.select((a) => a.value ?? const <String, String>{}),
    );

    final dash = dashAsync.value;
    final body = dash == null
        ? dashAsync.when(
            loading: () => const Padding(
              padding: EdgeInsets.symmetric(vertical: GraterTokens.xl),
              child: Center(child: CircularProgressIndicator()),
            ),
            error: (e, _) => AsyncErrorRetryView(
              message: 'Analytics error: $e',
              onRetry: () => ref.invalidate(diagnosticsProvider),
            ),
            data: (_) => const SizedBox.shrink(),
          )
        : Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (dashAsync.isLoading)
                const Padding(
                  padding: EdgeInsets.only(bottom: GraterTokens.sm),
                  child: LinearProgressIndicator(minHeight: 3),
                ),
              if (dashAsync.hasError)
                Padding(
                  padding: const EdgeInsets.only(bottom: GraterTokens.sm),
                  child: Text(
                    'Refresh failed: ${dashAsync.error}',
                    style: tt.bodySmall?.copyWith(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              // Tier 1: Primary Detox prescription + direct CTA
              DetoxCalloutSection(
                prescription: dash.recommendedDetox,
                reason: dash.detoxReason,
                busy: _startingDrill,
                onStartDetoxDrill: () => _startDetoxOrCheckpointDrill(context),
              ),
              const SizedBox(height: GraterTokens.md),
              // Tier 2: 2-up section entry cards (Mistakes | Syllabus) + Checkpoints
              LayoutBuilder(
                builder: (ctx, c) {
                  final mistakesCard = SectionEntryCard(
                    icon: PhosphorIconsRegular.clockCounterClockwise,
                    title: 'Mistakes & History',
                    subtitle:
                        '${dash.mistakesCount} missed · ${dash.sprintsCount} sprints',
                    onTap: () => Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => const MistakesHistoryScreen(),
                      ),
                    ),
                  );
                  final syllabusCard = SectionEntryCard(
                    icon: PhosphorIconsRegular.treeStructure,
                    title: 'Syllabus & Coverage',
                    subtitle: syllabusAsync.hasError
                        ? 'Tap to retry loading'
                        : activeTopics.isNotEmpty
                        ? '$masteredTopics/${activeTopics.length} mastered · $seenTopics seen'
                        : 'Active syllabus topics · PYQ sheets',
                    onTap: () => Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => const SyllabusScreen(),
                      ),
                    ),
                  );
                  if (c.maxWidth < 520) {
                    return Column(
                      children: [
                        mistakesCard,
                        const SizedBox(height: GraterTokens.sm),
                        syllabusCard,
                      ],
                    );
                  }
                  return Row(
                    children: [
                      Expanded(child: mistakesCard),
                      const SizedBox(width: GraterTokens.sm),
                      Expanded(child: syllabusCard),
                    ],
                  );
                },
              ),
              const SizedBox(height: GraterTokens.md),
              CheckpointComparisonCard(
                checkpoints: checkpoints,
                saving: _savingCheckpoint,
                startingDrill: _startingDrill,
                error: checkpointsAsync.hasError
                    ? '${checkpointsAsync.error}'
                    : null,
                onRetry: () => ref.invalidate(checkpointsProvider),
                onSaveCheckpoint: () => _saveCheckpoint(context),
                onStartWeeklyDrill: () => _startDetoxOrCheckpointDrill(context),
              ),
              const SizedBox(height: GraterTokens.lg),
              // Tier 3: Time-window selector right above the 4 windowed charts
              Align(
                alignment: Alignment.centerLeft,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 384),
                  child: GraterSegmentedControl<int>(
                    semanticLabel: 'Diagnostic window',
                    segments: const [(7, '7d'), (14, '14d'), (30, '30d')],
                    selected: days,
                    onChanged: (d) =>
                        ref.read(diagnosticsWindowProvider.notifier).set(d),
                  ),
                ),
              ),
              const SizedBox(height: GraterTokens.md),
              LayoutBuilder(
                builder: (_, c) {
                  final quad = QuadrantsSection(
                    quadrants: dash.quadrants,
                    titles: titles,
                  );
                  final cal = CalibrationSection(calibration: dash.calibration);
                  final bleed = BleedSection(
                    bleed: dash.bleed,
                    titles: titles,
                    onDrillTopic: (id) => _launchTopicDrill(context, id),
                  );
                  final roi = TopRoiSection(
                    topRoi: dash.topRoi,
                    titles: titles,
                    onDrillTopic: (id) => _launchTopicDrill(context, id),
                  );
                  if (c.maxWidth < 720) {
                    return Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        quad,
                        const SizedBox(height: GraterTokens.xl),
                        cal,
                        const SizedBox(height: GraterTokens.sm),
                        bleed,
                        const SizedBox(height: GraterTokens.lg),
                        roi,
                      ],
                    );
                  }
                  return Column(
                    children: [
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Expanded(child: quad),
                          const SizedBox(width: GraterTokens.lg),
                          Expanded(child: cal),
                        ],
                      ),
                      const SizedBox(height: GraterTokens.lg),
                      Row(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Expanded(child: bleed),
                          const SizedBox(width: GraterTokens.lg),
                          Expanded(child: roi),
                        ],
                      ),
                    ],
                  );
                },
              ),
              const SizedBox(height: GraterTokens.lg),
            ],
          );

    return Scaffold(
      appBar: AppBar(title: Text('Progress', style: tt.headlineMedium)),
      body: ResponsiveColumn(
        maxWidth: GraterTokens.dashboardMaxWidth,
        child: ListView(
          padding: EdgeInsets.fromLTRB(
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.pageMargin,
            GraterTokens.xl + MediaQuery.paddingOf(context).bottom,
          ),
          children: [body],
        ),
      ),
    );
  }
}
