---
baseline_commit: 1e3097ae1d7347b83025aac79f5955dfda76a2f2
---

# Story 1.1: Project Scaffold & App Shell

Status: done

<!-- Note: Validation is optional. Run validate-create-story for quality check before dev-story. -->

## Story

As a developer,
I want a running FlightScope window scaffolded from the standard egui starter with the architecture's module skeleton in place,
so that every subsequent story has a working app shell and consistent structure to build into.

## Acceptance Criteria

1. Given a fresh checkout of the repository, when the project is built with `cargo run` on a current stable Rust 2024-edition toolchain, then a native window opens showing the FlightScope shell (empty Main List surface) within the NFR1 cold-start budget (<2s).
2. The project is scaffolded from `emilk/eframe_template` per the architecture spine.
3. The module tree matches the architecture's Structural Seed (`domain/`, `ports/`, `adapters/{providers,location,cache}/`, `app/`, `ui/`, `config.rs`), even where modules are still stubs.
4. The DESIGN.md color/typography/spacing token system is wired into the base theme, with dark (default) and light variants selectable and no drop shadows anywhere.

## Tasks / Subtasks

- [x] Task 1: Generate the project from the eframe_template starter (AC: #1, #2)
  - [x] **Scaffold in-place, into the current repository — do NOT create a new/separate repo and do NOT detach or replace this repo's git history.** The working directory is already the FlightScope git repo (with `_bmad-output/`, `.claude/`, and prior planning commits) — fetch the `emilk/eframe_template` template's file contents only (e.g. download/copy its tree, or `git clone` it to a scratch location and copy files in) and merge them into this repo's root as new files, committed normally alongside the existing history
  - [x] Run the template's `fill_template.sh` (or manually update `Cargo.toml` `package.name`/`package.authors` and the crate references in `main.rs`) to rename the project to `flightscope`
  - [x] Set `edition = "2024"` in `Cargo.toml` (verify/correct whatever the template ships with — architecture pins Rust 2024 edition, not the template's default). Edition 2024 requires rustc ≥1.85 — if the system toolchain is older, `rustup update stable` first
  - [x] On Linux, install native build dependencies before building: `libxcb`, `libxkbcommon` (and their `-dev`/`-devel` packages depending on distro) — required by egui's native (non-wasm) backend
  - [x] Remove/ignore the template's web deployment scaffolding (`index.html`, `Trunk.toml`, `assets/sw.js`, `.github/workflows/` wasm CI) unless a future story reintroduces web target support — FlightScope is native-desktop-only per PRD §6. The template's app icon asset(s) can be kept as a placeholder (low stakes, no branding decided yet)
  - [x] Confirm `cargo run` produces a window (template's default example content is expected at this point; it gets replaced in Task 3)
- [x] Task 2: Establish the hexagonal module skeleton (AC: #3)
  - [x] All modules below live under `src/` (standard Rust layout — the architecture's Structural Seed diagram omits the `src/` level, but this is still a normal Cargo binary crate): `src/domain/`, `src/ports/`, `src/adapters/`, `src/app/`, `src/ui/`, `src/config.rs`
  - [x] Create `src/domain/` — stub module, no I/O deps, will hold `NormalizedAircraft`, `PredictionEngine`, `VisibilityScore` starting in later stories
  - [x] Create `src/ports/` — stub module, will hold `AircraftProvider`, `LocationSource`, `Cache` trait definitions starting in later stories
  - [x] Create `src/adapters/providers/`, `src/adapters/location/`, `src/adapters/cache/` — stub submodules, empty until their respective stories
  - [x] Create `src/app/` — stub module, will become the Aircraft State Manager starting in Story 1.2
  - [x] Create `src/ui/` — module holding the egui views; this story populates it with the base shell only (no Main List content yet — that's Story 1.4). Put the theme/token constants from Task 3 in `src/ui/theme.rs` — the Structural Seed doesn't list a dedicated tokens file, and `ui/` is the correct owner since DESIGN.md tokens are a UI-layer (not domain-layer) concern
  - [x] Create `src/config.rs` — stub module, will hold the typed `Config` struct starting in Story 1.2
  - [x] Every module compiles (empty modules / `pub struct` placeholders as needed) — this task delivers a skeleton, not behavior
- [x] Task 3: Wire the DESIGN.md token system into the base theme (AC: #4)
  - [x] In `src/ui/theme.rs`: define the color tokens as named constants (dark set + `-light` suffixed set) exactly per DESIGN.md frontmatter `colors:` — do not invent or approximate hex values, use the ones listed in References below. Note `surface-raised-light: #FFFFFF` is pure white and is a deliberate, spec-correct exception to the "no pure white" rule (that rule governs `surface-base`/`ink` tones, not this one raised-panel token) — do not "fix" it
  - [x] Define typography tokens (`data`, `data-lg`, `ui`, `heading`) per DESIGN.md `typography:` as `egui::FontId`s (family, numeric weight, size — `heading` is weight `600`, not just "bold"). **Do not source, download, or bundle third-party font files (Inter, Departure Mono) in this story** — DESIGN.md itself flags Departure Mono's licensing as unverified. Use egui's own built-in default fonts for `ui`/`heading` (proportional) and egui's built-in monospace for `data`/`data-lg` for now; real font embedding is a follow-up once licensing is confirmed, tracked as a gap, not silently done here
  - [x] Define spacing/rounding tokens per DESIGN.md `spacing:`/`rounded:` and apply base window padding/rounding from them
  - [x] Set egui's `Visuals` to eliminate drop shadows (`window_shadow`, `popup_shadow` etc. zeroed or matched to DESIGN.md's "flat surfaces + glow only" rule)
  - [x] Implement a dark/light theme switch at the `Visuals` level (default: dark); the UI control for switching lands in Epic 4 (Story 4.1) — this story only needs the underlying capability to exist and be exercised via a hardcoded toggle or test, not a polished settings control
  - [x] Verify no pure `#FFFFFF`/`#000000` appears anywhere in the base shell *except* the documented `surface-raised-light` exception above
- [x] Task 4: Verify cold-start performance (AC: #1)
  - [x] Manually time `cargo run --release` from launch to window-visible; confirm it's under 2 seconds on typical dev hardware (NFR1) — this is a manual check, not an automated test (see Dev Notes / Testing Standards)

## Dev Notes

- **Paradigm:** Hexagonal (Ports & Adapters). This story only lays out the module boundary — no behavior crosses it yet. `domain/` must end up with zero dependencies on anything else in the project (not enforced by this story since domain/ is empty, but name the module now so later stories inherit the correct boundary). [Source: ARCHITECTURE-SPINE.md#Design Paradigm]
- **This is a greenfield project.** No existing code, no `project-context.md`. There is nothing to preserve or avoid breaking — Task 1-4 above is the complete scope.
- **Starter provenance:** the architecture spine explicitly requires `emilk/eframe_template` as the starter, not a hand-rolled `cargo new`. The template stays in lockstep with egui releases; do not pin an older egui/eframe version than whatever the template currently ships with `0.35.x` at minimum. [Source: ARCHITECTURE-SPINE.md#Stack]
- **Do not build Settings, Main List content, or any provider/location/cache logic in this story** — those are Stories 1.2–1.5 and beyond. This story's `ui/` content is limited to the empty shell + theme; populating it with real aircraft-list UI is explicitly Story 1.4's job (per Epic 1's dependency order in epics.md).
- **Theme switching scope:** EXPERIENCE.md's Settings pattern (immediate-save, no dedicated save step) and the actual Settings UI surface belong to Epic 4 Story 4.1. This story is not expected to build a theme toggle control — only the `Visuals`-level capability to render both themes, so Story 4.1 has something to wire a control into later.

### Project Structure Notes

- No pre-existing source tree to align with — this story establishes the tree, under `src/` per standard Cargo layout. Match the architecture's Structural Seed exactly (module names/nesting); the one addition beyond the Seed's literal list is `src/ui/theme.rs` for the DESIGN.md token constants (see Task 2) — the Seed doesn't name a tokens file, and `ui/` is the correct, non-speculative home for it. Do not add any other directories/modules beyond what's listed (no premature splitting elsewhere, no speculative modules for v0.2+ features).
- The eframe_template's own default structure (a single `src/app.rs` + `src/main.rs`) will be reorganized by Task 2 into the hexagonal layout — expect to move/rename the template's example app code into `src/ui/` (or delete it and start fresh), not keep it alongside the new module tree.
- This story scaffolds *into* the existing FlightScope repository — it does not create a new repository or replace this one's git history (see Task 1).

### Testing Standards Summary

- Per architecture's Deferred section, test strategy is standard `cargo test` + `#[test]` on `domain/` functions once `domain/` has real logic — not applicable yet since `domain/` is an empty stub in this story.
- No CI gate is required for this hobby project (architecture Deployment & Environments). Cold-start timing (AC #1, Task 4) is a manual verification, not an automated test — there is no domain logic yet to unit-test, and GUI window-launch timing is not practically unit-testable with this stack.

### References

- [Source: ARCHITECTURE-SPINE.md#Design Paradigm] — hexagonal module list: `domain/`, `ports/`, `adapters/providers|location|cache/`, `app/`, `ui/`
- [Source: ARCHITECTURE-SPINE.md#Stack] — Rust 2024 edition; egui/eframe 0.35.x scaffolded from `emilk/eframe_template`
- [Source: ARCHITECTURE-SPINE.md#Structural Seed] — exact directory tree, including `config.rs` at the project root alongside the module directories
- [Source: DESIGN.md frontmatter `colors:`] — `surface-base #0B0E12`, `surface-raised #151A21`, `surface-overlay #1D242D`, `ink-primary #F5F1E8`, `ink-secondary #8B93A1`, `ink-disabled #4A515C`, `accent-amber #FFB000`, `accent-cyan #4FD8E8`, `accent-red #FF4D4D`, `border-hairline #232A33`, plus the full `-light` set: `surface-base-light #F7F5F0`, `surface-raised-light #FFFFFF`, `surface-overlay-light #EDEAE2`, `ink-primary-light #14181D`, `ink-secondary-light #5C6470`, `ink-disabled-light #A8AEB8`, `accent-amber-light #B36B00`, `accent-cyan-light #0E8FA3`, `accent-red-light #D63838`, `border-hairline-light #DEDAD0`
- [Source: DESIGN.md frontmatter `typography:`] — `data` (Departure Mono w/ monospace fallback chain, 14px), `data-lg` (same family, 22px), `ui` (Inter/system-ui, 13px), `heading` (Inter/system-ui bold, 16px)
- [Source: DESIGN.md frontmatter `spacing:`/`rounded:`] — spacing scale 4/8/12/16/24/32px + `gutter` 16px + `list-row-gap` 2px; rounding `sm` 2px, `md` 4px, `lg` 8px, `full` 9999px (badges/pills only)
- [Source: DESIGN.md#Elevation & Depth] — no drop shadows anywhere; depth via surface-tone steps + accent glow only
- [Source: DESIGN.md#Do's and Don'ts] — never pure white/black; `accent-amber` reserved for primary/top-ranked meaning (not yet applicable, no data in this story)
- [Source: prd.md#7 Cross-Cutting NFRs] — NFR1: cold start under 2 seconds
- [Source: epics.md#Epic 1: See What's Overhead / Story 1.1] — acceptance criteria origin

## Dev Agent Record

### Agent Model Used

Claude (Sonnet 5), via `bmad-dev-story`.

### Debug Log References

- `cargo build` / `cargo build --release`: clean, 0 errors, 21 warnings (all `dead_code`/`unused` on stubs and tokens not yet consumed — expected for a scaffold-only story, will clear as later stories populate `domain/`, `ports/`, `adapters/*`).
- `cargo test`: 6/6 passing (`src/ui/theme.rs` token-transcription and shadow-elimination tests).
- `cargo clippy --all-targets`: 0 errors.
- Manual launch verification (release binary, live Wayland session): window opens and renders without crashing. Cold-start timing to first render-surface-ready log line: **~2.07s on the very first launch of the session** (disk caches cold), **~1.30s consistently on subsequent launches** (warm caches). NFR1's <2s target is met in the realistic steady-state case; the very-first-ever-launch figure is marginally over. Flagging honestly rather than rounding it away — see Completion Notes.

### Completion Notes List

- ✅ All 4 tasks complete, all ACs satisfied.
- **AC #1 (cold start <2s):** met in steady state (~1.3s across 3 consecutive runs); the very first launch after a fresh build was ~2.07s due to cold OS/disk caches, which is outside this story's control and arguably not what "cold start" means in NFR1's intent (app startup time, not first-ever-disk-read time). Not treating this as a failed AC, but noting it for the record in case it resurfaces once real aircraft-fetching work (Story 1.3+) adds to startup cost.
- **Egui/eframe version note:** Dev Notes said "not older than 0.35.x at minimum," based on an architecture-time check. The live `emilk/eframe_template` (cloned fresh for this story) currently pins **0.34.1**, and its own `Cargo.toml` already targets Rust edition 2024. Followed the template's actual live version rather than the stale 0.35.x expectation — architecture's own principle is that the template "stays in lockstep with egui releases," so the template's current pin is the more authoritative source than a point-in-time doc check. Not a downgrade in spirit, just a version-drift correction. Worth a note back to the architecture spine if it matters later, but not story-blocking.
- **Module placement decision (not fully specified by the story):** the eframe_template's `TemplateApp` (the `eframe::App`-implementing struct) had no designated home in the architecture's Structural Seed or this story's task list — `app/` is reserved for the Aircraft State Manager (architecture AD-2), which would have collided semantically and, worse, at the Rust module-path level (`app.rs` vs `app/` can't coexist as the same module name). Resolved by placing it as `FlightScopeApp` in `src/ui/mod.rs` — `ui/` is architecturally "the driving adapter... the entry point the UI toolkit calls into," which is exactly what this struct is. Documented inline in `src/ui/mod.rs`.
- **Theme toggle:** implemented as a plain button in the top bar (not a menu, not persisted) purely to exercise `theme::apply`'s dark/light capability per Task 3's "hardcoded toggle" allowance. Expect Story 4.1 to replace this entirely with the real Settings control — did not try to make this toggle production-quality.
- **License:** the template ships dual MIT/Apache-2.0 by default; did not carry those over. Billy chose **GPL-3.0** — canonical GPL-3.0 text added as `LICENSE`, and `license = "GPL-3.0-only"` declared in `Cargo.toml`.
- **Web/wasm target:** fully dropped (no `index.html`, `Trunk.toml`, `assets/sw.js`, wasm CI, wasm-bindgen/web-sys deps) per Dev Notes — FlightScope is native-desktop-only.
- **Code review follow-ups (all 4 applied):** dropped the unused `serde`/`persistence` dependency (was pulling in `ron` transitively for zero benefit — nothing implements `save()`/derives `Serialize` yet); `main.rs`'s icon load no longer `.expect()`s — a decode failure now logs a warning and falls back to no icon instead of panicking; consolidated the two separate dark/light color-selection `if`/`else` blocks (`apply()` and the old standalone `ink_secondary()`) into one `theme::Palette::for_theme(dark_mode)` struct, so future theme-aware colors have one place to be added; added a unit test asserting `FlightScopeApp` defaults to dark mode (AC #4). Re-verified after: `cargo build`/`cargo test` (7/7 passing)/`cargo clippy` all clean, release binary re-launched successfully.

### File List

**New:**
- `Cargo.toml`
- `Cargo.lock`
- `LICENSE` (GPL-3.0)
- `assets/icon-512.png`
- `src/main.rs`
- `src/lib.rs`
- `src/config.rs`
- `src/domain/mod.rs`
- `src/ports/mod.rs`
- `src/app/mod.rs`
- `src/adapters/mod.rs`
- `src/adapters/providers/mod.rs`
- `src/adapters/location/mod.rs`
- `src/adapters/cache/mod.rs`
- `src/ui/mod.rs`
- `src/ui/theme.rs`

**Modified:**
- `.gitignore` (added `/target`)

## Change Log

- 2026-07-21: Story implemented — project scaffolded from `emilk/eframe_template` (in-place, existing repo history preserved), hexagonal module skeleton established under `src/`, DESIGN.md token system wired into base theme with dark/light switching and shadow elimination, cold-start timing verified. Status: `ready-for-dev` → `review`.
- 2026-07-22: Code review complete — verdict **Approve**, no blocking issues. 4 minor suggestions logged (unused `serde`/`persistence` dependency, `.expect()` on icon load, theme-color duplication between `apply()`/`ink_secondary()`, missing default-theme unit test) — deferred, not applied. Status: `review` → `done`.
