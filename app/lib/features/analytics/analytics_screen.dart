import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import '../../widgets/sprint_dialogs.dart';
import '../mistakes_history/mistakes_history_screen.dart';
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
  int _section = 0; // 0 = Overview, 1 = Diagnostics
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

  Future<void> _startDetoxDrill(BuildContext context) async {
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
        SnackBar(content: Text('Could not build detox drill: $e')),
      );
    } finally {
      if (mounted) setState(() => _startingDrill = false);
    }
  }

  Widget _buildOverview(
    BuildContext context,
    rust_api.DiagnosticDashboardDto dash,
    AsyncValue<List<rust_api.DiagnosticCheckpointDto>> checkpointsAsync,
  ) {
    final checkpoints = checkpointsAsync.value ?? const [];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        // 1. Primary coaching action
        DetoxCalloutSection(
          prescription: dash.recommendedDetox,
          reason: dash.detoxReason,
          busy: _startingDrill,
          onStartDetoxDrill: () => _startDetoxDrill(context),
        ),
        const SizedBox(height: GraterTokens.md),
        // 2. Review & history entry point (Syllabus lives in its own top-level tab)
        SectionEntryCard(
          icon: PhosphorIconsRegular.clockCounterClockwise,
          title: 'Mistakes & History',
          subtitle:
              '${dash.mistakesCount} missed · ${dash.sprintsCount} sprints',
          onTap: () => Navigator.of(context).push<void>(
            MaterialPageRoute<void>(
              builder: (_) => const MistakesHistoryScreen(),
            ),
          ),
        ),
        const SizedBox(height: GraterTokens.md),
        // 3. Longitudinal checkpoints (no duplicate Weekly checkpoint drill CTA)
        CheckpointComparisonCard(
          checkpoints: checkpoints,
          saving: _savingCheckpoint,
          error: checkpointsAsync.hasError ? '${checkpointsAsync.error}' : null,
          onRetry: () => ref.invalidate(checkpointsProvider),
          onSaveCheckpoint: () => _saveCheckpoint(context),
        ),
        const SizedBox(height: GraterTokens.md),
        Align(
          alignment: Alignment.centerLeft,
          child: TextButton.icon(
            onPressed: () => setState(() => _section = 1),
            icon: PhosphorIcon(PhosphorIconsRegular.chartBar, size: 18),
            label: const Text('Explore detailed diagnostics'),
          ),
        ),
      ],
    );
  }

  Widget _buildDiagnostics(
    BuildContext context,
    int days,
    rust_api.DiagnosticDashboardDto dash,
    Map<String, String> titles,
  ) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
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
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final tt = Theme.of(context).textTheme;
    final days = ref.watch(diagnosticsWindowProvider);
    final dashAsync = ref.watch(diagnosticsProvider);
    final checkpointsAsync = ref.watch(checkpointsProvider);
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
              if (_section == 0)
                _buildOverview(context, dash, checkpointsAsync)
              else
                _buildDiagnostics(context, days, dash, titles),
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
          children: [
            Align(
              alignment: Alignment.centerLeft,
              child: ConstrainedBox(
                constraints: const BoxConstraints(maxWidth: 384),
                child: GraterSegmentedControl<int>(
                  semanticLabel: 'Progress section',
                  segments: const [(0, 'Overview'), (1, 'Diagnostics')],
                  selected: _section,
                  onChanged: (s) => setState(() => _section = s),
                ),
              ),
            ),
            const SizedBox(height: GraterTokens.lg),
            body,
          ],
        ),
      ),
    );
  }
}
