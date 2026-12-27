# Attribution and licensing

## Upstream corpus

The question bank in `gate-pyq/` comes from the **GATE CS Archive** by NL Plug Solutions / `SathiyarajS`:

- Site: <https://gate.nlplug.com/>
- Repository: <https://github.com/SathiyarajS/gate-pyq>
- Content licence: **CC BY-NC-SA 4.0** (non-commercial, attribution, share-alike)
- Code licence: MIT

`grater` is a personal, non-commercial study tool. Any adaptation of the upstream data (solutions, explanations, topic groupings, discrepancy notes, paraphrases, redrawn figures) must:

1. Give credit by linking to the upstream repository above.
2. State that changes were made.
3. Be released under CC BY-NC-SA 4.0 if distributed.

## GATE question papers

The GATE question papers, official answer keys, and the cropped question images in `gate-pyq/site-assets/q/` are the work of their original setters — the Indian Institutes of Technology and the Indian Institute of Science that organise GATE. They are reproduced for students' study, with source and year cited, and are **not** covered by the MIT or CC BY-NC-SA licences. `grater` claims no rights in them.

## Distributed builds and derived data

`grater` is published as a **personal, non-commercial** study tool. The compiled
bundles (`content_repo/`, `out/`, `app/assets/content.db`, `app/assets/assets.bin`,
and the Linux AppImage, Windows portable ZIP and Android APK releases) contain:

- **Adapted data** derived from `SathiyarajS/gate-pyq` — reformatted question
  records, ASTs, topic mappings, solutions, explanations and compressed question
  images. Changes were made to compile and compress the corpus for offline use;
  these adaptations are shared under **CC BY-NC-SA 4.0** with credit to
  <https://github.com/SathiyarajS/gate-pyq>.
- **Cropped GATE question images** (WebP) taken from the original GATE question
  papers, reproduced with source and year cited for study purposes. These are
  the work of the IITs/IISc that organise GATE and are **not** covered by the
  MIT or CC BY-NC-SA licences; `grater` claims no rights in them.

No GATE question papers are redistributed as whole documents. If you are a
rights holder and want anything changed or removed, please contact the upstream
maintainers at <https://github.com/SathiyarajS/gate-pyq/issues>.

## Design blueprint

The architecture and initial specifications derive from `docs/reference/design-blueprint.md` (personal conversation export).
