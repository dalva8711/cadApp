# Design Brief

Captured during the planning session on 2026-12-13.

## Product in one line

A fast, beautiful, Apple-feeling CAD app written in Rust for people who 3D print. You can model parts yourself, or describe them to a built-in Claude agent that builds them for you, and then export them to your slicer.

## Decisions

| Topic | Decision |
|---|---|
| Language | Rust throughout. The app should launch fast, download small, and feel snappy. |
| Modeling style | The standard CAD workflow: **parametric sketch → feature modeling**. You draw constrained 2D sketches and turn them into solids with extrude, revolve, fillet, and similar features. Every step lives in an editable **history timeline**, so changing a dimension rebuilds the model. |
| Look and feel | **Apple-like**: clean, calm, generous spacing, SF-style typography, soft translucency, subtle motion, and native macOS conventions. Ships with **light and dark themes** that follow the system setting by default. This is a key differentiator, since few CAD apps feel this way. |
| AI agent | **Chat → editable steps.** The user pastes their own Claude API key. In a chat panel they describe a part, and Claude builds it by calling the same CAD operations a human uses. The result appears as normal, editable steps in the history timeline, and the user can tweak values or ask for revisions. |
| Getting to the printer | **Export STL and 3MF**, plus an "Open in slicer" button for Bambu Studio, PrusaSlicer, and Cura. There is no direct printer connection and no built-in slicer, at least for now. |
| Specifications | Always visible: dimensions, bounding box, volume, surface area, estimated weight and filament use for the chosen material, and printability warnings. |
| Platforms | macOS first, since it's the user's machine and the Apple-like target. Windows and Linux follow later. |

## Design principles

1. **Beginner-friendly, pro-capable.** Common actions are one click away, and advanced options are revealed progressively.
2. **Fast is a feature.** Target a cold start under 1 second, 60+ fps in the viewport, and a download under about 50 MB.
3. **Nothing is a black box.** AI output is ordinary, inspectable CAD history, never an opaque mesh.
4. **Print-aware.** The app knows the part is going to a 3D printer and helps with that by showing wall thickness, overhangs, fit on the build plate, and material estimates.
5. **Calm UI.** Use one accent color, few borders, and real hierarchy. Every pixel earns its place.
