# ADR-0002: Deterministic Lane-Based Commit Graph Engine & Virtualized SVG Canvas

## Status
Accepted (`v0.1.0`)

## Context
Displaying complex Git DAG histories (multiple branches, octopus merges, disconnected components, and truncated history boundaries) requires a stable, non-overlapping lane assignment and edge routing layout. Calculating DAG topology on every React render or passing raw UI pixel coordinates from Rust would violate layer boundaries or degrade UI responsiveness on 2,000+ commit histories.

## Decision
Split graph calculation cleanly between backend topology and frontend projection:
1. **Topological & Lane Layout in Rust (`crates/repolens-core/src/git/graph.rs`)**:
   - Compute `CommitGraph` (`GraphNode[]`, `GraphEdge[]`, `laneCount`) purely in `repolens-core` via `build_commit_graph_from_history`.
   - Guarantee strict parent-after-child row ordering via `normalize_topological_order` (O(N) fast path + deterministic Kahn's algorithm using `BinaryHeap<Reverse<usize>>`, rejecting self-parents and cycles).
   - Run a single-pass `active_lanes` reservation state machine preserving first-parent mainline continuity (`commit_lane < el`), converging branches into their leftmost active lane, minimizing edge crossings (`crossing_count`), pruning trailing `None` slots, and marking missing/truncated parents with `is_boundary` edges.
2. **Projection & Virtualized SVG in TypeScript (`src/features/graph/layout.ts`, `CommitGraphCanvas.tsx`)**:
   - Project `(row, lane)` indices to pixel coordinates, cubic Bezier S-curves, multi-row routed elbows, and fanned-out boundary stubs inside pure helper `computeGraphLayout`.
   - Virtualize rendered DOM nodes and spanning edges in `sliceVisibleGraph` (`overscanRows = 8`, filtering edges where `maxRow >= startRow && minRow <= endRow`) inside a single transformed SVG `<g>` supporting pan, cursor-anchored zoom, and ARIA `listbox`/`option` keyboard navigation.

## Consequences
### Positive
- **Deterministic & reproducible**: Identical `CommitHistory` inputs always produce identical `row`, `lane`, and `routeLane` outputs regardless of window size, zoom level, or OS DPI.
- **Clean separation of concerns**: Rust owns graph invariants (verified by `assert_graph_invariants` in `graph_integration.rs`) without knowing pixel sizes or colors; TypeScript owns visual styling, text truncation, pan/zoom, and DOM virtualization.
- **Accessible, crisp rendering**: Virtualized SVG keeps DOM size proportional to viewport height (~20–35 rows) while retaining native keyboard roving focus (`ArrowUp`/`ArrowDown`/`Home`/`End`), screen-reader labels, and crisp vector scaling.

### Trade-offs
- **Two-stage data model**: Adding new graph node properties requires updating both Rust `GraphNode` (`models/graph.rs`) and TS `GraphNode` (`src/types/repository.ts`) + `layout.ts`.
- **Ultra-dense zoom-out edge count**: Because `sliceVisibleGraph` renders all edges spanning `[startRow, endRow]`, zooming out far on wide histories increases visible SVG `<path>` elements; mitigated by clamping `MIN_GRAPH_ZOOM = 0.35` and `MAX_HISTORY_LIMIT = 50_000`.

## Alternatives Considered
1. **Computing lane layout in TypeScript on the frontend**: Rejected to keep graph algorithms testable alongside `git2` traversal in Rust and to offload topological work off the browser main thread into `spawn_blocking`.
2. **Returning pixel coordinates directly from Rust**: Rejected because pixel spacing, typography metrics, and dark-theme pill sizing belong to the presentation layer.
3. **HTML5 `<canvas>` rendering**: Rejected because `<canvas>` sacrifices declarative DOM accessibility (`role="listbox"`/`"option"`, roving `tabIndex`, `<title>` tooltips) and CSS crispness without significant benefit when SVG elements are virtualized.
