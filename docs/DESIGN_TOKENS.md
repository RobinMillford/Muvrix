# MUVRIX — Canonical Design Tokens & Reconciliation

Single source of truth: **`crates/muvrix-ui/src/branding.rs` `BrandPalette`** +
**`crates/muvrix-ui/src/design_tokens.rs`** + locked **`DESIGN.md`**. No conflicting
duplicate tokens. Visionless-agent contract: everything measurable; contrast
verified programmatically (WCAG 2.1) in `design_tokens::tests`. **Not** visually
inspected here; human screenshot review still required (see Phase 9 report).

## Suggested vs canonical (reconciled — nothing duplicated)

| Concept | User suggested | Existing locked | **Canonical chosen** | WCAG (measured) |
|---|---|---|---|---|
| Main bg | `#0B1117` | `OBSIDIAN #080D12` | `#080D12` | text 17.8 / 14.8 |
| Secondary bg | `#101A22` | `SECONDARY_BG #111A22` | `#111A22` | reconciled |
| Card | `#14232D` | `SLATE_SURFACE #18212B` | `#18212B` | text 14.8 / card |
| Elevated | `#1A2D38` | `ELEVATED_CARD #202B36` | `#202B36` | reconciled |
| Border default | `#293C47` | `BORDER_SLATE #34434D` | `#34434D` | ~1.5 subtle |
| Border subtle | `#20313B` | `BORDER_SUBTLE #293540` | `#293540` | ~1.5 subtle |
| Primary text | `#F3F6F8` | `PRIMARY_TEXT #F4F5F0` | `#F4F5F0` | 17.8 |
| Secondary text | `#B8C5CD` | `SECONDARY_TEXT #A5AFB9` | `#A5AFB9` | 8.76 / 7.3 |
| Muted | `#91A1AB` | (none) | `SECONDARY_TEXT` | **no second grey** |
| Accent | `#B4F36B` | **`ELECTRIC_LIME #C5F36A`** | `#C5F36A` | **one accent; conflict noted** |
| Accent hover | `#C6FF83` | `ELECTRIC_LIME_HOVER #D7F58C` | `#D7F58C` | 16.1 |
| Accent pressed | `#91D84B` | `ELECTRIC_LIME_PRESSED #AADC55` | `#AADC55` | 12.15 |
| On-accent fg | dark | `OBSIDIAN` | `#080D12` | 15.23 |

**Measured user-suggested palette (not applied; reconciled):** primary 17.5/14.8;
secondary 10.8/9.1; muted 7.1/6.0; accent 14.4/12.2; on-accent 14.4; all ≥ WCAG AA.
It is *consistent* but **not** applied because `DESIGN.md` + `BrandPalette` are
locked, tested (`exact_palette_hex_matches_svg_tokens`, contrast tests), and
reconciliation forbids duplicate conflicting tokens. Change `BrandPalette` +
`DESIGN.md` + `CustomTheme::obsidian_lime` together if you want those exact hexes.

## Conflicts surfaced (not silently overwritten)

1. **Accent**: suggested `#B4F36B` vs locked `ELECTRIC_LIME #C5F36A`. **Kept `#C5F36A`** (one accent, brand, tested). 
2. **Backgrounds**: suggested `#0B1117/#101A22/#14232D/#1A2D38` vs locked `#080D12/#111A22/#18212B/#202B36`. **Kept locked.**
3. **Muted text**: suggested `#91A1AB`. **No second grey**; `TEXT_MUTED == TEXT_SECONDARY`. (`#91A1AB` measured 7.1/6.0 = AA, but unused.)
4. **Radii**: suggested control 6 / card 12 / panel 14. Locked `RADIUS_CONTROL=6`, `RADIUS_PANEL=10`, "one radius per level". **Kept 6/10.** `design_tokens::radius::{CONTROL=6,CARD=PANEL=RADIUS_PANEL}`. 
5. **Type sizes**: suggested title 26-30 / section 19-22 / body 14-15 / meta 12-13. `design_tokens::type_scale` sets `PAGE_TITLE=28, SECTION_TITLE=20, BODY=14, META=12`; existing app already ≥12; tiny 9.5/10/10.5 are being reconciled upward; `strong` recolors + `Inter-Bold`. 
6. **Fonts**: suggested Inter + JetBrains Mono. **Already embedded** (SIL OFL) in `assets/fonts`, `fonts.rs`. 
7. **Spacing**: 4/8 grid. `design_tokens::space` + existing `RADIUS_*`; `SPACING` 4·8·12·16·20·24. 

## Reusable components (egui immediate mode; no per-frame allocs)

Existing + added in `ui_components.rs` / `icons.rs`, all on shared tokens:
`primary_button`, `secondary_button`, `card_frame`, `highlighted_card_frame`, `hero_frame`,
`nav_tab`, `section_header`, `empty_state_box`, `keycap`, `badge_pill`, `stat_card`,
`search_field`, `icons::{icon_button,icon_button_sized,primary_icon_button,electric_play_button,icon_text_button,icon_label}`.
All use `BrandPalette`, `RADIUS_CONTROL/PANEL`, `design_tokens::space/type_scale`, `Margin`, `FontFamily::Inter-Bold`; no `Color32::from_rgb`/`from_gray` in views; consistent heights `control::{BUTTON,INPUT,ICON_BUTTON,HIT_TARGET_MIN=44}`.

## Verification

`cargo fmt`, `cargo check --workspace`, `cargo clippy --workspace --all-targets`, `cargo test --workspace`.
`design_tokens::tests`: contrast ≥4.5 normal / ≥3 UI / AAA checks; 4pt grid; type floor; no-duplicate-alias.
