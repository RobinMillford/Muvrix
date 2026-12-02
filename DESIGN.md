# Muvrix design system

The product is a video player. The video is the content; everything else is
chrome and must get out of its way. One idea per screen, set with mass; no
decoration that does not carry information.

## Principles

1. **Video first.** The player HUD is near-invisible: controls appear on intent
   (pointer, key, focus) and fade otherwise. Chrome never competes with frames.
2. **One accent.** Electric lime is the only signal colour. It marks the
   active state, the primary action, and nothing else.
3. **One radius per level.** Panel surfaces share `RADIUS_PANEL` (10); controls,
   badges and keycaps use `RADIUS_CONTROL` (6). No ad-hoc 12/14/16 mixes.
4. **Flat by default.** No gradients, glows, or drop shadows on chrome. A scrim
   over video is allowed only for text legibility.
5. **Tokens, not literals.** Every colour comes from `BrandPalette`
   (`crates/muvrix-ui/src/branding.rs`). No `Color32::from_rgb` outside the
   token module and `from_gray` in views.
6. **The body face carries labels.** Monospace is reserved for code, timestamps
   and keycaps. Metadata, badges and table heads use the body face, smaller and
   untracked. No all-caps labels or eyebrow text.
7. **Content is real.** Never invent a metric, a codec value, a count or a
   rating. Missing data is shown as absent, not fabricated.

## Tokens

Palette (`BrandPalette`):

| token | value | use |
| --- | --- | --- |
| `OBSIDIAN` | `#080D12` | window background |
| `SECONDARY_BG` | `#111A22` | rails, hero band |
| `SLATE_SURFACE` | `#18212B` | cards |
| `ELEVATED_CARD` | `#202B36` | hover / raised |
| `BORDER_SUBTLE` | `#293540` | dividers |
| `BORDER_SLATE` | `#34434D` | structural borders |
| `PRIMARY_TEXT` | `#F4F5F0` | body and headings |
| `SECONDARY_TEXT` | `#A5AFB9` | captions, metadata |
| `ELECTRIC_LIME` | `#C5F36A` | the one accent |
| `ELECTRIC_LIME_HOVER` | `#D7F58C` | lime hover |
| `ACCENT_BLUE` | `#50B4FF` | alternate profile accent only |
| `SCRIM` | `#000000` | legibility scrim over video; always with explicit alpha (`with_alpha`) |

Radii: `RADIUS_PANEL = 10`, `RADIUS_CONTROL = 6`.
Spacing scale: 4 · 8 · 12 · 16 · 20 · 24.
Type: body ≥ 12 px in dense chrome, ≥ 16 px for reading copy; headings one
weight, one colour. Faces: **Inter** (proportional) and **JetBrains Mono**
(monospace), embedded under `assets/fonts/` (SIL OFL 1.1); body face carries
labels, monospace reserved for code, timestamps and keycaps.

## Motion

- `transform` and `opacity` only; never animate layout properties.
- Every transition has a reduced-motion fallback; `MuvrixApp::reduce_motion`
  forces `Style::animation_time = 0` and instant HUD/OSD snapping.
- No `transition: all` equivalent (no blanket widget animation).

## Player HUD

- A single control cluster: previous, rewind, play/pause, forward, next.
- The seek rail is the widest element; time labels sit at its ends.
- Secondary controls (audio, subtitles, speed, stats) live behind one menu,
  not scattered across the bar.
- Top scrim shows title and, at most, one line of metadata.
- Keyboard focus is always visible; controls are reachable without a pointer.

## Anti-slop bans

No purple-to-blue gradients, card-in-card, emoji as icons, hand-drawn browser
chrome, decorative status dots, middle-dot-joined meta strings, arrows glued to
link text, invented numbers, or all-caps labels. Badges are not monospace.
