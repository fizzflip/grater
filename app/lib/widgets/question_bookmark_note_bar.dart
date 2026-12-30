import 'package:flutter/services.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:material_ui/material_ui.dart';

import '../state/providers.dart';
import '../theme/app_icons.dart';
import '../theme/grater_theme.dart';
import 'grater_widgets.dart';

/// Enforces Rust's `chars().count()` (Unicode scalar value / rune) limit so
/// astral-plane emoji never diverge from Flutter UTF-16 `maxLength`.
class _RuneLimitFormatter extends TextInputFormatter {
  final int maxRunes;
  const _RuneLimitFormatter(this.maxRunes);

  @override
  TextEditingValue formatEditUpdate(
    TextEditingValue oldValue,
    TextEditingValue newValue,
  ) {
    if (newValue.text.runes.length <= maxRunes) return newValue;
    final clipped = String.fromCharCodes(newValue.text.runes.take(maxRunes));
    return TextEditingValue(
      text: clipped,
      selection: TextSelection.collapsed(offset: clipped.length),
    );
  }
}

/// Compact local-first bookmark toggle and short revision note bar (<= 500 chars).
///
/// Strictly post-submit in active Sprint (`SprintRunnerScreen`) and always visible
/// in `AnswerReviewScreen` and `QuestionViewerScreen`.
class QuestionBookmarkNoteBar extends ConsumerStatefulWidget {
  final String itemId;

  const QuestionBookmarkNoteBar({super.key, required this.itemId});

  @override
  ConsumerState<QuestionBookmarkNoteBar> createState() =>
      _QuestionBookmarkNoteBarState();
}

class _QuestionBookmarkNoteBarState
    extends ConsumerState<QuestionBookmarkNoteBar> {
  final TextEditingController _noteCtrl = TextEditingController();
  int _loadSeq = 0;
  int _writeSeq = 0;
  bool _loading = true;
  bool _saving = false;
  bool _bookmarked = false;
  String _savedNote = '';
  bool _editingNote = false;
  String? _error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void didUpdateWidget(covariant QuestionBookmarkNoteBar oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.itemId != widget.itemId) {
      _editingNote = false;
      _saving = false;
      _writeSeq++;
      _error = null;
      _load();
    }
  }

  @override
  void dispose() {
    _noteCtrl.dispose();
    super.dispose();
  }

  Future<void> _load() async {
    final targetId = widget.itemId;
    final seq = ++_loadSeq;
    setState(() {
      _loading = true;
      _error = null;
    });
    try {
      final ann = await ref
          .read(bridgeProvider)
          .getQuestionAnnotation(itemId: targetId);
      if (!mounted || seq != _loadSeq || widget.itemId != targetId) return;
      _noteCtrl.text = ann.noteText;
      setState(() {
        _bookmarked = ann.isBookmarked;
        _savedNote = ann.noteText;
        _loading = false;
      });
    } catch (e) {
      if (!mounted || seq != _loadSeq || widget.itemId != targetId) return;
      setState(() {
        _error = '$e';
        _loading = false;
      });
    }
  }

  Future<void> _toggleBookmark() async {
    if (_saving || _loading) return;
    final targetId = widget.itemId;
    final loadSeq = _loadSeq;
    final writeSeq = ++_writeSeq;
    final next = !_bookmarked;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await ref
          .read(bridgeProvider)
          .setQuestionBookmark(itemId: targetId, bookmarked: next);
      if (!mounted ||
          loadSeq != _loadSeq ||
          writeSeq != _writeSeq ||
          widget.itemId != targetId) {
        return;
      }
      setState(() {
        _bookmarked = next;
        _saving = false;
      });
      ref.invalidate(savedQuestionsProvider);
    } catch (e) {
      if (!mounted ||
          loadSeq != _loadSeq ||
          writeSeq != _writeSeq ||
          widget.itemId != targetId) {
        return;
      }
      setState(() {
        _error = 'Could not update bookmark: $e';
        _saving = false;
      });
    }
  }

  Future<void> _saveNote() async {
    if (_saving || _loading) return;
    final targetId = widget.itemId;
    final loadSeq = _loadSeq;
    final writeSeq = ++_writeSeq;
    final text = _noteCtrl.text.trim();
    if (text.runes.length > 500) {
      setState(() => _error = 'Note must be 500 characters or fewer.');
      return;
    }
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await ref
          .read(bridgeProvider)
          .setQuestionNote(itemId: targetId, noteText: text);
      if (!mounted ||
          loadSeq != _loadSeq ||
          writeSeq != _writeSeq ||
          widget.itemId != targetId) {
        return;
      }
      setState(() {
        _savedNote = text;
        _editingNote = false;
        _saving = false;
      });
      ref.invalidate(savedQuestionsProvider);
    } catch (e) {
      if (!mounted ||
          loadSeq != _loadSeq ||
          writeSeq != _writeSeq ||
          widget.itemId != targetId) {
        return;
      }
      setState(() {
        _error = 'Could not save note: $e';
        _saving = false;
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final cs = Theme.of(context).colorScheme;
    final tt = Theme.of(context).textTheme;

    return GraterCard(
      surfaceColor: cs.surfaceContainerLow,
      borderRadius: BorderRadius.circular(GraterTokens.radiusMd),
      padding: const EdgeInsets.symmetric(
        horizontal: GraterTokens.md,
        vertical: GraterTokens.sm,
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: GraterTokens.sm,
            runSpacing: GraterTokens.xs,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  FilterChip(
                    avatar: PhosphorIcon(
                      _bookmarked
                          ? PhosphorIconsFill.bookmarkSimple
                          : PhosphorIconsRegular.bookmarkSimple,
                      size: 16,
                      color: _bookmarked ? cs.primary : cs.onSurfaceVariant,
                    ),
                    label: Text(_bookmarked ? 'Saved' : 'Save'),
                    selected: _bookmarked,
                    onSelected: _loading || _saving
                        ? null
                        : (_) => _toggleBookmark(),
                  ),
                  const SizedBox(width: GraterTokens.sm),
                  TextButton.icon(
                    onPressed: _loading || _saving
                        ? null
                        : () => setState(() => _editingNote = !_editingNote),
                    icon: PhosphorIcon(
                      PhosphorIconsRegular.notePencil,
                      size: 16,
                    ),
                    label: Text(
                      _editingNote
                          ? 'Cancel'
                          : _savedNote.isEmpty
                          ? 'Add note'
                          : 'Edit note',
                    ),
                  ),
                ],
              ),
              if (_savedNote.isNotEmpty && !_editingNote)
                Text(
                  '${_savedNote.runes.length}/500',
                  style: GraterTokens.captionMono.copyWith(
                    color: cs.onSurfaceVariant,
                  ),
                ),
            ],
          ),
          if (!_editingNote && _savedNote.isNotEmpty) ...[
            const SizedBox(height: GraterTokens.xs),
            Text(
              _savedNote,
              style: tt.bodySmall?.copyWith(color: cs.onSurface),
            ),
          ],
          if (_editingNote) ...[
            const SizedBox(height: GraterTokens.sm),
            ValueListenableBuilder<TextEditingValue>(
              valueListenable: _noteCtrl,
              builder: (_, val, _) => TextField(
                controller: _noteCtrl,
                inputFormatters: const [_RuneLimitFormatter(500)],
                maxLines: 3,
                minLines: 1,
                decoration: InputDecoration(
                  hintText: 'Trap reminder or shortcut…',
                  counterText: '${val.text.runes.length}/500',
                  isDense: true,
                ),
              ),
            ),
            const SizedBox(height: GraterTokens.xs),
            Align(
              alignment: Alignment.centerRight,
              child: FilledButton(
                onPressed: _saving ? null : _saveNote,
                child: const Text('Save note'),
              ),
            ),
          ],
          if (_error != null) ...[
            const SizedBox(height: GraterTokens.xs),
            Text(_error!, style: tt.bodySmall?.copyWith(color: cs.error)),
          ],
        ],
      ),
    );
  }
}
