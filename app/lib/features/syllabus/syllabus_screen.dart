import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../../bridge/bridge.dart' as rust_api;
import '../../core/formatters.dart';
import '../../state/providers.dart';
import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';
import '../../widgets/shared_components.dart';
import 'topic_pyq_sheet_screen.dart';

/// Full 11-domain / 56-topic syllabus coverage view (54 active + 2 muted deprecated).
class SyllabusScreen extends ConsumerWidget {
  final bool embedded;
  const SyllabusScreen({super.key, this.embedded = false});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final syllabusAsync = ref.watch(syllabusProgressProvider);

    return Scaffold(
      appBar: AppBar(
        automaticallyImplyLeading: !embedded,
        leading: embedded
            ? null
            : IconButton(
                tooltip: 'Back to Progress',
                icon: PhosphorIcon(PhosphorIconsRegular.arrowLeft, size: 20),
                onPressed: () => Navigator.pop(context),
              ),
        title: Text('Syllabus & Coverage', style: tt.headlineMedium),
      ),
      body: syllabusAsync.when(
        loading: () => const Center(child: CircularProgressIndicator()),
        error: (e, _) => AsyncErrorRetryView(
          message: 'Could not load syllabus: $e',
          onRetry: () => ref.invalidate(syllabusProgressProvider),
        ),
        data: (topics) {
          final grouped = <String, List<rust_api.TopicProgressDto>>{};
          for (final t in topics) {
            grouped.putIfAbsent(t.domain, () => []).add(t);
          }
          final active = topics.where((t) => !t.deprecated2027).toList();
          final masteredCount = active.where((t) => t.mastered).length;
          final seenTopics = active.where((t) => t.seenN > 0).length;
          final domainOrder = grouped.keys.toList();

          return ResponsiveColumn(
            maxWidth: GraterTokens.dashboardMaxWidth,
            child: ListView(
              padding: EdgeInsets.fromLTRB(
                GraterTokens.pageMargin,
                GraterTokens.md,
                GraterTokens.pageMargin,
                GraterTokens.xl + MediaQuery.paddingOf(context).bottom,
              ),
              children: [
                GraterCard(
                  surfaceColor: cs.surfaceContainerLow,
                  padding: const EdgeInsets.all(GraterTokens.lg),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        '$masteredCount/${active.length} active topics mastered',
                        style: tt.titleMedium?.copyWith(
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.xs),
                      Text(
                        '$seenTopics seen · mastered means FSRS-7 recall ≥ 75%',
                        style: tt.bodySmall?.copyWith(
                          color: cs.onSurfaceVariant,
                          fontFeatures: const [FontFeature.tabularFigures()],
                        ),
                      ),
                      const SizedBox(height: GraterTokens.sm),
                      LinearProgressIndicator(
                        value: active.isEmpty
                            ? 0
                            : masteredCount / active.length,
                        minHeight: 8,
                        borderRadius: BorderRadius.circular(9999),
                        backgroundColor: cs.surfaceContainerHighest,
                        color: GraterTokens.success(dark),
                      ),
                    ],
                  ),
                ),
                const SizedBox(height: GraterTokens.lg),
                for (final domain in domainOrder) ...[
                  _DomainSection(domain: domain, topics: grouped[domain]!),
                  const SizedBox(height: GraterTokens.md),
                ],
              ],
            ),
          );
        },
      ),
    );
  }
}

class _DomainSection extends StatelessWidget {
  final String domain;
  final List<rust_api.TopicProgressDto> topics;

  const _DomainSection({required this.domain, required this.topics});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final dark = Theme.of(context).brightness == Brightness.dark;
    final active = topics.where((t) => !t.deprecated2027).toList();
    final mastered = active.where((t) => t.mastered).length;
    final weight = active.fold<double>(0.0, (s, t) => s + t.csWeight);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Text(formatDomainLabel(domain), style: tt.titleMedium),
            ),
            Text(
              '${weight.toStringAsFixed(1)}m · $mastered/${active.length}',
              style: GraterTokens.captionMono.copyWith(
                color: cs.onSurfaceVariant,
              ),
            ),
          ],
        ),
        const SizedBox(height: GraterTokens.sm),
        GraterCard(
          padding: EdgeInsets.zero,
          child: Column(
            children: [
              for (var i = 0; i < topics.length; i++) ...[
                if (i > 0) const Divider(height: 1),
                _TopicRow(topic: topics[i], dark: dark),
              ],
            ],
          ),
        ),
      ],
    );
  }
}

class _TopicRow extends StatelessWidget {
  final rust_api.TopicProgressDto topic;
  final bool dark;

  const _TopicRow({required this.topic, required this.dark});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final muted = topic.deprecated2027;
    return ColoredBox(
      color: muted ? cs.surfaceContainer : Colors.transparent,
      child: InkWell(
        onTap: () => Navigator.of(context).push<void>(
          MaterialPageRoute<void>(
            builder: (_) => TopicPyqSheetScreen(topic: topic),
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.all(GraterTokens.md),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Text(
                      topic.title,
                      style: tt.titleSmall?.copyWith(
                        color: muted ? cs.onSurfaceVariant : cs.onSurface,
                      ),
                    ),
                  ),
                  if (!muted && topic.cardCount > 0) ...[
                    const SizedBox(width: GraterTokens.xs),
                    StatusBadge(
                      label: '${topic.cardCount} cards',
                      background: cs.secondaryContainer,
                      foreground: cs.onSecondaryContainer,
                    ),
                  ],
                  TopicRevisionAction(
                    topicId: topic.id,
                    topicTitle: topic.title,
                    compact: true,
                  ),
                ],
              ),
              const SizedBox(height: GraterTokens.xs),
              Wrap(
                spacing: GraterTokens.sm,
                runSpacing: GraterTokens.xs,
                children: [
                  Text(
                    muted
                        ? 'Deprecated 2027 · ${topic.totalN} archived PYQs'
                        : '${topic.seenN}/${topic.gradeableN} seen · '
                              '${topic.recallPct.toStringAsFixed(0)}% recall · '
                              '${topic.csWeight.toStringAsFixed(1)}m',
                    style: tt.bodySmall?.copyWith(
                      color: cs.onSurfaceVariant,
                      fontFeatures: const [FontFeature.tabularFigures()],
                    ),
                  ),
                  if (!muted && topic.dueN > 0)
                    StatusBadge(
                      label: '${topic.dueN} due',
                      background: GraterTokens.warningContainer(dark),
                      foreground: GraterTokens.onWarningContainer(dark),
                    ),
                  if (!muted && topic.weakPrereqIds.isNotEmpty)
                    StatusBadge(
                      label: '${topic.weakPrereqIds.length} weak prereq',
                      background: cs.errorContainer,
                      foreground: cs.onErrorContainer,
                    ),
                ],
              ),
              if (!muted) ...[
                const SizedBox(height: GraterTokens.sm),
                LinearProgressIndicator(
                  value: (topic.recallPct / 100.0).clamp(0.0, 1.0),
                  minHeight: 5,
                  borderRadius: BorderRadius.circular(GraterTokens.radiusFull),
                  backgroundColor: cs.surfaceContainerHighest,
                  color: topic.mastered
                      ? GraterTokens.success(dark)
                      : cs.primary,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}
