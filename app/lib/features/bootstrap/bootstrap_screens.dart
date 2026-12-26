import 'package:material_ui/material_ui.dart';

import '../../theme/app_icons.dart';
import '../../theme/grater_theme.dart';
import '../../widgets/grater_widgets.dart';

/// First frame while the bundled offline corpus is copied into the app support dir.
class BootstrapLoadingScreen extends StatelessWidget {
  const BootstrapLoadingScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;
    final wide =
        MediaQuery.sizeOf(context).width >= GraterTokens.wideBreakpoint;
    return Scaffold(
      body: Center(
        child: Padding(
          padding: const EdgeInsets.all(GraterTokens.pageMargin),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Text(
                'grater',
                style: (wide ? tt.displayLarge : tt.displayMedium)?.copyWith(
                  color: cs.onSurface,
                ),
              ),
              const SizedBox(height: GraterTokens.lg),
              SizedBox(
                width: 240,
                child: LinearProgressIndicator(
                  minHeight: 6,
                  borderRadius: BorderRadius.circular(9999),
                  backgroundColor: cs.surfaceContainerHighest,
                  color: cs.primary,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class StartupErrorScreen extends StatelessWidget {
  final String error;
  final String? userDbPath;
  final String? contentDbPath;
  final VoidCallback? onRetry;
  const StartupErrorScreen({
    super.key,
    required this.error,
    this.userDbPath,
    this.contentDbPath,
    this.onRetry,
  });

  @override
  Widget build(BuildContext context) {
    final storeLine = userDbPath ?? 'unresolved';
    final corpusLine = contentDbPath ?? 'unresolved';
    return MaterialApp(
      title: 'grater · Startup Error',
      debugShowCheckedModeBanner: false,
      theme: graterLightTheme,
      darkTheme: graterDarkTheme,
      themeMode: ThemeMode.system,
      home: Builder(
        builder: (context) {
          final cs = Theme.of(context).colorScheme;
          final tt = Theme.of(context).textTheme;
          return Scaffold(
            body: SafeArea(
              child: Center(
                child: SingleChildScrollView(
                  padding: const EdgeInsets.all(GraterTokens.pageMargin),
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 448),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        Container(
                          width: 48,
                          height: 48,
                          decoration: BoxDecoration(
                            color: cs.errorContainer,
                            shape: BoxShape.circle,
                          ),
                          alignment: Alignment.center,
                          child: PhosphorIcon(
                            PhosphorIconsFill.warningCircle,
                            size: 24,
                            color: cs.error,
                          ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        Text(
                          'Startup Error',
                          style: tt.labelMedium?.copyWith(
                            color: cs.onSurfaceVariant,
                          ),
                        ),
                        const SizedBox(height: GraterTokens.xs),
                        Text(
                          'Could not open local study store',
                          style: tt.headlineLarge,
                        ),
                        const SizedBox(height: GraterTokens.sm),
                        Text(
                          'The offline SQLite database or GATE CS question corpus failed to '
                          'initialize on this device. Your existing revision history has not '
                          'been modified.',
                          style: tt.bodyMedium?.copyWith(
                            color: cs.onSurfaceVariant,
                          ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        GraterCard(
                          surfaceColor: cs.surfaceContainerLow,
                          borderRadius: BorderRadius.circular(
                            GraterTokens.radiusMd,
                          ),
                          padding: EdgeInsets.zero,
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: GraterTokens.md,
                                  vertical: GraterTokens.sm,
                                ),
                                child: Row(
                                  mainAxisAlignment:
                                      MainAxisAlignment.spaceBetween,
                                  children: [
                                    Text(
                                      'Diagnostic log',
                                      style: tt.titleSmall,
                                    ),
                                    Text(
                                      'ERR_CORPUS_INIT',
                                      style: GraterTokens.captionMono.copyWith(
                                        color: cs.error,
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                              const Divider(height: 1),
                              Padding(
                                padding: const EdgeInsets.all(GraterTokens.md),
                                child: SelectableText(
                                  '$error\nstore: $storeLine\ncorpus: $corpusLine',
                                  style: GraterTokens.captionMono.copyWith(
                                    color: cs.onSurfaceVariant,
                                  ),
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(height: GraterTokens.lg),
                        SizedBox(
                          width: double.infinity,
                          child: FilledButton.icon(
                            onPressed: onRetry,
                            icon: PhosphorIcon(
                              PhosphorIconsRegular.arrowClockwise,
                              size: 18,
                            ),
                            label: const Text('Retry initialization'),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}
