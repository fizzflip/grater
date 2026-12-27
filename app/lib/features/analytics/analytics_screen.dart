import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../state/providers.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/sprint_dialogs.dart';
import '../mistakes_history/mistakes_history_screen.dart';
import 'analytics_sections.dart';

class AnalyticsScreen extends ConsumerWidget {
  const AnalyticsScreen({super.key});

  Future<void> _launchTopicDrill(
    BuildContext context,
    WidgetRef ref,
    String topicId,
  ) {
    final titles = ref.read(topicTitlesProvider).value ?? const {};
    return launchTopicDrillWithFeedback(
      context,
      ref,
      topicId: topicId,
      topicTitle: titles[topicId] ?? topicId,
      originTab: 3,
    );
  }

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final tt = Theme.of(context).textTheme;
    final days = ref.watch(diagnosticsWindowProvider);
    final dashAsync = ref.watch(diagnosticsProvider);
    final titles = ref.watch(
      topicTitlesProvider.select((a) => a.value ?? const <String, String>{}),
    );

    return Scaffold(
      appBar: AppBar(title: Text('Progress', style: tt.headlineMedium)),
      body: ResponsiveColumn(
        maxWidth: 896,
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
                  semanticLabel: 'Diagnostic window',
                  segments: const [(7, '7d'), (14, '14d'), (30, '30d')],
                  selected: days,
                  onChanged: (d) =>
                      ref.read(diagnosticsWindowProvider.notifier).set(d),
                ),
              ),
            ),
            const SizedBox(height: GraterTokens.md),
            dashAsync.when(
              loading: () => const Padding(
                padding: EdgeInsets.symmetric(vertical: GraterTokens.xl),
                child: Center(child: CircularProgressIndicator()),
              ),
              error: (e, _) => Padding(
                padding: const EdgeInsets.symmetric(vertical: GraterTokens.xl),
                child: Center(child: Text('Analytics error: $e')),
              ),
              data: (dash) => Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  DetoxCalloutSection(
                    prescription: dash.recommendedDetox,
                    reason: dash.detoxReason,
                  ),
                  const SizedBox(height: GraterTokens.md),
                  MistakesEntryCard(
                    mistakesCount: dash.mistakesCount,
                    sprintsCount: dash.sprintsCount,
                    onTap: () => Navigator.of(context).push<void>(
                      MaterialPageRoute<void>(
                        builder: (_) => const MistakesHistoryScreen(),
                      ),
                    ),
                  ),
                  const SizedBox(height: GraterTokens.lg),
                  QuadrantsSection(quadrants: dash.quadrants, titles: titles),
                  const SizedBox(height: GraterTokens.xl),
                  CalibrationSection(calibration: dash.calibration),
                  const SizedBox(height: GraterTokens.sm),
                  BleedSection(
                    bleed: dash.bleed,
                    titles: titles,
                    onDrillTopic: (id) => _launchTopicDrill(context, ref, id),
                  ),
                  const SizedBox(height: GraterTokens.lg),
                  TopRoiSection(
                    topRoi: dash.topRoi,
                    titles: titles,
                    onDrillTopic: (id) => _launchTopicDrill(context, ref, id),
                  ),
                  const SizedBox(height: GraterTokens.lg),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
