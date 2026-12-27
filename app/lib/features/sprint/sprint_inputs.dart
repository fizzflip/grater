import 'package:material_ui/material_ui.dart';

import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

/// Empty-queue placeholder when Sprint tab is opened before starting a queue.
class SprintEmptyQueueView extends StatelessWidget {
  final VoidCallback onGoToToday;

  const SprintEmptyQueueView({super.key, required this.onGoToToday});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Scaffold(
      appBar: AppBar(
        title: const Text('Sprint'),
        actions: [
          Padding(
            padding: const EdgeInsets.only(right: GraterTokens.pageMargin),
            child: Center(
              child: Text(
                '0 / 0',
                style: GraterTokens.captionMono.copyWith(
                  color: cs.onSurfaceVariant,
                ),
              ),
            ),
          ),
        ],
      ),
      body: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(GraterTokens.pageMargin),
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 420),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                Container(
                  width: 56,
                  height: 56,
                  decoration: BoxDecoration(
                    color: cs.surfaceContainerHigh,
                    borderRadius: BorderRadius.circular(GraterTokens.radiusLg),
                  ),
                  alignment: Alignment.center,
                  child: PhosphorIcon(
                    PhosphorIconsRegular.lightning,
                    size: 26,
                    color: cs.onSurfaceVariant,
                  ),
                ),
                const SizedBox(height: GraterTokens.lg),
                Text(
                  'No active sprint queue',
                  style: tt.headlineLarge,
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: GraterTokens.sm),
                Text(
                  'Start a Daily Sprint from Today or drill a topic from Progress.',
                  style: tt.bodyMedium?.copyWith(color: cs.onSurfaceVariant),
                  textAlign: TextAlign.center,
                ),
                const SizedBox(height: GraterTokens.lg),
                SizedBox(
                  width: double.infinity,
                  child: FilledButton.icon(
                    onPressed: onGoToToday,
                    icon: PhosphorIcon(
                      PhosphorIconsRegular.calendarCheck,
                      size: 18,
                    ),
                    label: const Text('Go to Today'),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class SprintNatInput extends StatelessWidget {
  final TextEditingController controller;
  final bool enabled;
  final VoidCallback onChanged;
  final VoidCallback onClear;

  const SprintNatInput({
    super.key,
    required this.controller,
    required this.enabled,
    required this.onChanged,
    required this.onClear,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Enter numeric value', style: tt.labelMedium),
        const SizedBox(height: GraterTokens.sm),
        ValueListenableBuilder<TextEditingValue>(
          valueListenable: controller,
          builder: (_, value, _) => ConstrainedBox(
            constraints: const BoxConstraints(minHeight: 44),
            child: TextField(
              controller: controller,
              enabled: enabled,
              onChanged: (_) => onChanged(),
              keyboardType: const TextInputType.numberWithOptions(
                decimal: true,
                signed: true,
              ),
              style: GraterTokens.mono(size: 15).copyWith(color: cs.onSurface),
              decoration: InputDecoration(
                hintText: 'e.g. 10 or 10.5',
                hintStyle: GraterTokens.mono(
                  size: 15,
                ).copyWith(color: cs.outline),
                contentPadding: const EdgeInsets.symmetric(
                  horizontal: GraterTokens.md,
                  vertical: GraterTokens.sm,
                ),
                suffixIcon: value.text.isEmpty
                    ? null
                    : IconButton(
                        tooltip: 'Clear numeric input',
                        icon: PhosphorIcon(PhosphorIconsRegular.x, size: 16),
                        onPressed: enabled ? onClear : null,
                      ),
              ),
            ),
          ),
        ),
        const SizedBox(height: GraterTokens.xs),
        Text(
          'Integer or decimal up to 2 places. No units needed.',
          style: tt.bodySmall,
        ),
      ],
    );
  }
}

class SprintFullTextOptions extends StatelessWidget {
  final String qType;
  final List<String> labels;
  final int? mcqSelected;
  final int msqMask;
  final bool enabled;
  final ValueChanged<int> onSelect;

  const SprintFullTextOptions({
    super.key,
    required this.qType,
    required this.labels,
    required this.mcqSelected,
    required this.msqMask,
    required this.enabled,
    required this.onSelect,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(height: GraterTokens.sm),
          Builder(
            builder: (_) {
              final selected =
                  (qType == 'MCQ' && mcqSelected == i) ||
                  (qType == 'MSQ' && ((msqMask >> i) & 1) == 1);
              final label = i < labels.length
                  ? labels[i]
                  : 'Option ${String.fromCharCode(65 + i)}';
              return GraterCard(
                onTap: enabled ? () => onSelect(i) : null,
                padding: const EdgeInsets.all(GraterTokens.md),
                borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
                surfaceColor: selected
                    ? cs.secondaryContainer
                    : cs.surfaceContainerLow,
                border: Border.all(
                  color: selected ? cs.primary : cs.outlineVariant,
                  width: selected ? 2 : 1,
                ),
                child: Row(
                  children: [
                    Text(
                      String.fromCharCode(65 + i),
                      style: GraterTokens.mono(size: 14).copyWith(
                        color: selected
                            ? cs.onSecondaryContainer
                            : cs.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(width: GraterTokens.md),
                    Expanded(
                      child: Text(
                        label,
                        style: tt.bodyMedium?.copyWith(
                          color: selected
                              ? cs.onSecondaryContainer
                              : cs.onSurface,
                        ),
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        ],
      ],
    );
  }
}

class SprintDockedOptions extends StatelessWidget {
  final String qType;
  final int? mcqSelected;
  final int msqMask;
  final bool enabled;
  final ValueChanged<int> onSelect;

  const SprintDockedOptions({
    super.key,
    required this.qType,
    required this.mcqSelected,
    required this.msqMask,
    required this.enabled,
    required this.onSelect,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    return Row(
      children: [
        for (var i = 0; i < 4; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final letter = String.fromCharCode(65 + i);
                final selected =
                    (qType == 'MCQ' && mcqSelected == i) ||
                    (qType == 'MSQ' && ((msqMask >> i) & 1) == 1);
                return Semantics(
                  button: true,
                  selected: selected,
                  label: 'Option $letter',
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(minHeight: 44),
                    child: GraterCard(
                      onTap: enabled ? () => onSelect(i) : null,
                      padding: const EdgeInsets.symmetric(
                        vertical: GraterTokens.sm,
                      ),
                      borderRadius: BorderRadius.circular(
                        GraterTokens.radiusMd,
                      ),
                      surfaceColor: selected
                          ? cs.secondaryContainer
                          : cs.surface,
                      border: Border.all(
                        color: selected ? cs.primary : cs.outlineVariant,
                      ),
                      child: Center(
                        child: Text(
                          letter,
                          style: tt.titleMedium?.copyWith(
                            color: selected
                                ? cs.onSecondaryContainer
                                : cs.onSurface,
                          ),
                        ),
                      ),
                    ),
                  ),
                );
              },
            ),
          ),
        ],
      ],
    );
  }
}

class SprintConfidenceSubmitRow extends StatelessWidget {
  final String qType;
  final bool enabled;
  final ValueChanged<String> onSubmit;

  const SprintConfidenceSubmitRow({
    super.key,
    required this.qType,
    required this.enabled,
    required this.onSubmit,
  });

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final options = qType == 'NAT'
        ? const [('GUESS', 'Guess'), ('SURE', 'Sure')]
        : const [('GUESS', 'Guess'), ('FIFTY', '50-50'), ('SURE', 'Sure')];

    return Row(
      children: [
        for (var i = 0; i < options.length; i++) ...[
          if (i > 0) const SizedBox(width: GraterTokens.sm),
          Expanded(
            child: Builder(
              builder: (_) {
                final (code, label) = options[i];
                final (bg, fg, border) = switch (code) {
                  'GUESS' => (
                    cs.surfaceContainerHigh,
                    cs.onSurface,
                    BorderSide(color: cs.outlineVariant),
                  ),
                  'FIFTY' => (
                    cs.secondaryContainer,
                    cs.onSecondaryContainer,
                    BorderSide.none,
                  ),
                  _ => (cs.primary, cs.onPrimary, BorderSide.none),
                };
                return FilledButton(
                  onPressed: enabled ? () => onSubmit(code) : null,
                  style: FilledButton.styleFrom(
                    backgroundColor: bg,
                    foregroundColor: fg,
                    side: border,
                    shape: const StadiumBorder(),
                    padding: const EdgeInsets.symmetric(
                      horizontal: GraterTokens.md,
                      vertical: GraterTokens.sm,
                    ),
                    minimumSize: const Size.fromHeight(44),
                  ),
                  child: Text(label),
                );
              },
            ),
          ),
        ],
      ],
    );
  }
}
