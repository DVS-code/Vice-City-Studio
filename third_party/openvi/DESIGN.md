---
name: OpenVI
description: A dense, dark desktop explorer for game files, lit by one magenta-violet-cyan accent.
colors:
  background: '#121212'
  card: '#171717'
  popover: '#1b1b1b'
  secondary: '#1e1e1e'
  muted: '#252525'
  border: '#2d2d2d'
  input: '#383838'
  muted-foreground: '#9c9c9c'
  foreground: '#f0f0f0'
  accent-from: '#ff4fa3'
  accent-mid: '#a855f7'
  accent-to: '#38d6ff'
  accent-solid: '#dd5593'
  on-accent: '#1d0a12'
  live: '#3fd6f2'
  destructive: '#f0735f'
  warning: '#e2ad4b'
  sunset: '#f2915f'
typography:
  display:
    fontFamily: 'Barlow Condensed, Barlow, ui-sans-serif, sans-serif'
    fontWeight: 700
    lineHeight: 0.95
    letterSpacing: '0.01em'
  title:
    fontFamily: 'Barlow, ui-sans-serif, system-ui, sans-serif'
    fontWeight: 600
  body:
    fontFamily: 'Barlow, ui-sans-serif, system-ui, sans-serif'
    fontSize: '0.875rem'
    fontWeight: 400
    lineHeight: 1.5
  label:
    fontFamily: 'Barlow, ui-sans-serif, system-ui, sans-serif'
    fontSize: '0.75rem'
    fontWeight: 400
  mono:
    fontFamily: 'Geist Mono Variable, ui-monospace, Cascadia Code, monospace'
    fontSize: '0.875rem'
rounded:
  sm: '5px'
  md: '7.5px'
  lg: '10px'
  xl: '12.5px'
  2xl: '15px'
spacing:
  row-height: '24px'
  toolbar-height: '44px'
  tabs-height: '32px'
components:
  button-primary:
    backgroundColor: '{colors.accent-from}'
    textColor: '{colors.on-accent}'
    typography: '{typography.label}'
    rounded: '{rounded.sm}'
    height: '24px'
    padding: '0 8px'
  button-tool:
    backgroundColor: '{colors.background}'
    textColor: '{colors.foreground}'
    typography: '{typography.label}'
    rounded: '{rounded.sm}'
    height: '28px'
    padding: '0 6px'
  button-tool-hover:
    backgroundColor: '{colors.muted}'
  tab:
    backgroundColor: '{colors.background}'
    textColor: '{colors.muted-foreground}'
    typography: '{typography.label}'
    rounded: '{rounded.md}'
    height: '28px'
    padding: '0 12px'
  tab-active:
    backgroundColor: '{colors.card}'
    textColor: '{colors.foreground}'
  list-header:
    backgroundColor: '{colors.card}'
    textColor: '{colors.muted-foreground}'
    typography: '{typography.label}'
    height: '28px'
    padding: '0 12px'
---

# Design System: OpenVI

## Overview

**Creative North Star: "The Night Workbench"**

OpenVI looks like a workbench lit at night: neutral dark surfaces that recede, a thin line of colour where work is
happening, and instruments (lists, panels, a 3D view) packed close together. It is a desktop tool in the OpenIV
tradition, not an app: density and legibility come before decoration, and the user judges it by eye, so every pixel
of chrome has to earn its place.

The colour does not set the mood by being everywhere; it marks the one thing that matters now (the selection, the
focus, the progress, the active tab, the brand). Everything else is grey. Depth is by thin borders and tonal steps,
not shadows. Loading never blanks or moves the layout.

**Key Characteristics:**

- Dark only (`color-scheme: dark`), neutral greys from `#121212` to `#383838`.
- One gradient accent (magenta, violet, cyan) used sparingly.
- 14 px Barlow text, compact 24 to 32 px controls, 24 px list rows.
- Folder tree left, grouped details list right, path bar and filter on top, status bar at the bottom.
- Fonts bundled (Fontsource), the app works offline.

## Colors

A grey ladder with a single gradient accent and four fixed semantic colours.

### Primary

- **Hot Magenta** (#ff4fa3, `accent-from`): the first stop of the gradient and the `primary` token: selection tint
  (15 % behind a 2 px left inset bar), keyboard focus ring, text selection (45 %).
- **Signal Violet** (#a855f7, `accent-mid`): middle of the gradient; folders in the explorer.
- **Scope Cyan** (#38d6ff, `accent-to`): end of the gradient and `highlight`; 3D models in the explorer.
- **Dusty Rose** (#dd5593, `accent-solid`): small accent text, such as group headers, where the gradient cannot be used.
- **Ink on Accent** (#1d0a12, `on-accent`): text on the gradient.

### Neutral

- **Workbench Black** (#121212, `background`): the window.
- **Panel Graphite** (#171717, `card`): active tab, list header, panels.
- **Menu Graphite** (#1b1b1b, `popover`): menus and floating panels.
- **Raised Graphite** (#1e1e1e, `secondary`): hover on list rows.
- **Muted Slate** (#252525, `muted`): button hover, skeletons, scrollbars, separators.
- **Hairline** (#2d2d2d, `border`): every border and divider.
- **Field Grey** (#383838, `input`): input strokes.
- **Dim Text** (#9c9c9c, `muted-foreground`): secondary text and column headers.
- **Bright Text** (#f0f0f0, `foreground`): main text.

### Semantic

- **Error Coral** (#f0735f, `destructive`), **Notice Amber** (#e2ad4b, `warning`), **Presence Cyan** (#3fd6f2,
  `live`, presence only), **Sunset** (#f2915f, `sunset`).

### Named Rules

**The Thin Line Rule.** The gradient appears only as a thin or small mark: the logo text, the primary button, the
progress bar, the active tab underline. It never fills a panel.

**The Grey Is the Interface Rule.** Surfaces, borders and text are neutral. Colour means something (kind of item,
selection, state), never decoration.

**The Entry Colours Rule.** In the explorer, folders are violet, archives magenta, models cyan, other files muted.

## Typography

**Display Font:** Barlow Condensed (with Barlow, ui-sans-serif)
**Body Font:** Barlow (with ui-sans-serif, system-ui)
**Label/Mono Font:** Geist Mono Variable (with ui-monospace, Cascadia Code)

**Character:** A condensed, uppercase display face for titles and the logo beside a plain, readable grotesque for
everything else, with a monospace for the data that must align.

### Hierarchy

- **Display** (700, uppercase, line height 0.95, tracking 0.01em): page titles and the logo, `font-display`.
- **Title** (600): section and card titles, `font-title`.
- **Body** (400, 14 px, line height 1.5): everything by default.
- **Label** (400, 12 px): toolbar buttons, tabs, list headers, status bar.
- **Mono** (Geist Mono, 14 px): code, identifiers, offsets, hashes, sizes, `font-mono`.

### Named Rules

**The Mono for Data Rule.** Anything the user may copy or compare (hash, offset, id, path) is monospace; prose is Barlow.

## Layout

A fixed desktop frame: a 44 px toolbar (open, back, forward, up, index, path bar, filter), a 32 px strip of section
tabs, then the content, then a status bar. The explorer shows a folder tree on the left, a grouped details list in
the middle and a preview pane on the right; catalog sections (Vehicles, Characters, Clothes, Weapons, Animations,
Cutscenes, Audio, Text, Map, Interiors) take the whole width and open items in the same viewers. Rows are 24 px;
controls 24 to 32 px; gaps 4 to 12 px. Long lists are virtualised. Loading keeps the layout: replaced content stays,
blurred under a spinner (`BusyOverlay`); content not yet there is a skeleton of its final size. 3D views are
double-buffered (`useBufferedScene`). Monaco's theme (`apps/desktop/src/lib/monaco.ts`) repeats the tokens.

## Elevation & Depth

Flat by default. Depth comes from tonal steps (background, card, popover) and 1 px `border` lines, not shadows. Three
accent halos at the top of the window (13 %, 9 %, 11 % at 10 %, 55 %, 95 % of the width) are the only ambient light.
The one shadow is `shadow-lg` on the floating busy chip over a blurred view.

### Named Rules

**The Flat-By-Default Rule.** No shadows at rest; a floating element earns one only because it covers something.

## Shapes

Small, even radii: 5 px (`sm`) on tool buttons and list rows, 7.5 px (`md`) on tabs and chips, up to 10 to 15 px for
large panels. Borders are 1 px `border`. The selected row carries a 2 px inset bar on its left in `primary`. Focus is
a 2 px `primary` outline offset by 2 px, on everything.

## Components

### Buttons

- **Shape:** 5 px radius (`sm`).
- **Tool button:** 28 px high, icon (16 px) with an optional 12 px label, transparent, `muted` on hover, 35 % opacity
  when disabled.
- **Primary:** gradient background, `on-accent` text, 600 weight, 24 to 32 px high. One per view at most.

### Tabs (sections)

- Text 12 px, muted; active tab gets the `card` background, bright text and a 2 px gradient underline.

### Lists

- 24 px rows, grouped by type under a `card` header with dim 12 px column titles; hover `secondary`; selected
  `primary` at 15 % with the left inset bar. Unnamed resources show their offset, dimmed.

### Inputs

- Filter box in the toolbar; `input` stroke, same 5 px radius; Enter searches every indexed archive.

### Viewers

- Preview pane on the right; double-click or Open puts the item in place of the list. The 3D view is double-buffered
  and plays a model's animations (clip, play and pause, timeline, speed).

## Do's and Don'ts

### Do:

- **Do** keep the app dark, dense and keyboard-first: arrows, Enter and Backspace work in every list.
- **Do** take colours from the tokens in `packages/theme/theme.css`; never hard-code a hex.
- **Do** reserve the final space for anything still loading (skeleton) and keep replaced content on screen.
- **Do** honour `data-reduce-motion="true"`: animations and transitions off.
- **Do** write English UI text, short and factual.

### Don't:

- **Don't** make it look like a casual app: no cards-on-cards, marketing copy or large rounded panels.
- **Don't** use the gradient as a fill for panels or backgrounds.
- **Don't** add shadows to resting surfaces.
- **Don't** fetch fonts or assets from the network.
- **Don't** use the Rockstar logo, typeface or "VI" lettering that imitates the game's logo.
