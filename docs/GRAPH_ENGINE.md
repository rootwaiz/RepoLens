# RepoLens Deterministic Commit Graph Engine

The RepoLens commit graph splits cleanly into two deterministic stages:

1. **Topological & Lane Layout Engine (`crates/repolens-core/src/git/graph.rs`)**: Pure topological normalization, lane slot allocation, first-parent mainline continuity, crossing minimization, and boundary stub detection, producing `CommitGraph`.
2. **Coordinate Projection & Virtualized SVG Canvas (`src/features/graph/layout.ts`, `src/features/graph/CommitGraphCanvas.tsx`)**: Pure pixel geometry projection, SVG path synthesis (lines, cubic Beziers, routed elbows, boundary fan-outs), viewport math, and virtualized interactive rendering.

---

## 1. Backend Graph Engine (`crates/repolens-core/src/git/graph.rs`)

### 1.1 Entry Points

- `build_commit_graph(repo: &Repository, options: &HistoryOptions) -> Result<CommitGraph, CoreError>`: Reads bounded history via `read_commit_history(repo, options)` (`Sort::TOPOLOGICAL | Sort::TIME`) and delegates to `build_commit_graph_from_history`.
- `build_commit_graph_from_history(history: &CommitHistory) -> Result<CommitGraph, CoreError>`: Pure function operating purely on `&CommitHistory` parent relationships—reusable in unit/integration tests without a live `git2::Repository`.

Empty histories immediately return `CommitGraph` with empty `nodes`/`edges` and `lane_count: 0`. Non-empty histories first deduplicate OIDs into `unique_commits` and `raw_index_by_oid` while preserving input order.

### 1.2 Topological Normalization (`normalize_topological_order`)

Because graph rendering requires every parent commit to appear on a strictly greater row index than all of its visible children (`parent_row > child_row`), `normalize_topological_order` guarantees topological ordering even if input history is slightly out of order (e.g., skewed author timestamps or synthetic fixtures):

1. **Linear Fast Path**: Scans all commits once checking whether any visible parent has `parent_idx <= idx`. If none do, returns `(0..n).collect()` with zero extra allocations.
2. **Deterministic Kahn's Algorithm Fallback**:
   - Builds `visible_parents[idx]` (deduplicated visible parent indices per commit) and `remaining_children[parent_idx]` (in-degree count of visible child commits).
   - Rejects self-referencing commits (`parent_idx == idx`) with `CoreError::UnsupportedRepositoryState`.
   - Seeds a min-heap `BinaryHeap<Reverse<usize>>` with all commits having `remaining_children == 0` (tips). Using `Reverse<usize>` breaks ties by original input index, keeping output deterministic and aligned with `revwalk` time ordering.
   - Pops `idx`, appends it to `ordered`, and decrements `remaining_children` for each visible parent, pushing parents reaching `0`.
   - If `ordered.len() != n`, returns `CoreError::UnsupportedRepositoryState("Commit history contains a cycle in parent relationships.")`.

### 1.3 Active-Lane State Machine

```mermaid
flowchart TD
    ROW["Process commit at row (top to bottom)"]
    MATCH{"Any active_lanes[i] == Some(row)?"}
    CONV["Take primary_lane = matching_lanes[0]; clear all matching_lanes to None"]
    TIP{"First parent visible in row_by_oid?"}
    PICKB["pick_branch_lane_for_parent(active_lanes, parent_row) or first_free_lane"]
    PARENTS["Iterate unique parent_oids (parent_index, parent_oid)"]
    MISS{"Parent outside visible history?"}
    BOUND["Emit boundary PendingEdge (to_row: None); if parent_index == 0 mark commit_lane_occupied_by_boundary"]
    FIRST{"parent_index == 0 (first parent)?"}
    EL_CHECK{"existing_lane = find_best_lane_for_target(parent_row, commit_lane)"}
    KEEP["Reserve active_lanes[commit_lane] = Some(parent_row); route_lane = commit_lane"]
    USE_EL["Route onto existing_lane (el)"]
    MERGE_ROUTE{"existing_lane for parent_row?"}
    NEW_LANE["pick_free_lane_near(active_lanes, commit_lane, excluded); reserve new_lane"]
    TRIM["Pop trailing None slots from active_lanes"]

    ROW --> MATCH
    MATCH -->|"Yes"| CONV --> PARENTS
    MATCH -->|"No (branch tip)"| TIP
    TIP -->|"Try near parent's lane"| PICKB --> PARENTS
    PARENTS --> MISS
    MISS -->|"Yes"| BOUND
    MISS -->|"No"| FIRST
    FIRST -->|"Yes"| EL_CHECK
    EL_CHECK -->|"None or commit_lane < el"| KEEP --> PARENTS
    EL_CHECK -->|"Some(el) and el <= commit_lane"| USE_EL --> PARENTS
    FIRST -->|"No (merge parent)"| MERGE_ROUTE
    MERGE_ROUTE -->|"Some(el)"| USE_EL
    MERGE_ROUTE -->|"None"| NEW_LANE --> PARENTS
    PARENTS -->|"All parents routed"| TRIM
```

`active_lanes: Vec<Option<usize>>` tracks the next expected row index (`Some(target_row)`) reserved along each vertical lane column (`0..lane_count`). At each `row`:

#### Step A: Assign `commit_lane` & Free Converging Lanes
1. Collects all `matching_lanes` where `active_lanes[lane_idx] == Some(row)`.
2. If non-empty:
   - `commit_lane = matching_lanes[0]` (leftmost converging lane).
   - **All** slots in `matching_lanes` are cleared to `None`, freeing lanes whose vertical segments terminate at this node.
3. If empty (commit is a visible tip or root of a new branch component):
   - Looks up `parent_oids.first()` in `row_by_oid`. If visible at `parent_row`, `pick_branch_lane_for_parent(&active_lanes, parent_row)` evaluates every lane currently targeting `parent_row` as an anchor and chooses the nearest free lane via `pick_free_lane_near`, minimizing `(crossing_count, abs_diff, candidate)`.
   - Otherwise calls `first_free_lane(&active_lanes)` (first `None` slot or `active_lanes.len()`).

#### Step B: Route Parent Edges & Reserve Lanes
Iterating `(parent_index, parent_oid)` with `seen_parents` deduplication:

1. **Boundary / Missing Parents** (`parent_oid` absent from `row_by_oid`):
   - Emits `PendingEdge { to_row: None, route_lane: commit_lane, is_boundary: true, is_merge_edge: parent_index > 0 }`.
   - Sets `has_missing_parents = true` on the resulting `GraphNode`.
   - If `parent_index == 0`, sets `commit_lane_occupied_by_boundary = true` so subsequent merge parent edges at the same row do not reuse `commit_lane` and visually collide with the downward boundary stub.
2. **First-Parent Continuity (`parent_index == 0`)**:
   - Calls `find_best_lane_for_target(&active_lanes, parent_row, commit_lane)`, scoring candidate lanes targeting `parent_row` by `(crossing_count, lane.abs_diff(commit_lane), lane)`.
   - `None`: Reserves `active_lanes[commit_lane] = Some(parent_row)` and sets `route_lane = commit_lane`.
   - `Some(el)` with `commit_lane < el`: Keeps the mainline straight on the leftmost `commit_lane` by setting `active_lanes[commit_lane] = Some(parent_row)` and `route_lane = commit_lane`, **intentionally leaving `el` reserved** until `parent_row` is reached so earlier branch edges already traveling down `el` do not collide with intermediate nodes on `commit_lane`.
   - `Some(el)` with `el <= commit_lane`: Routes onto `el` (`route_lane = el`), letting `commit_lane` end cleanly into the existing parent lane.
3. **Merge Parents (`parent_index > 0`)**:
   - Marks `is_merge_edge = true`.
   - If `find_best_lane_for_target` returns `Some(el)`, routes directly into `el`.
   - Otherwise calls `pick_free_lane_near(&active_lanes, commit_lane, excluded)` (excluding `commit_lane` when `commit_lane_occupied_by_boundary` is true), reserves `active_lanes[new_lane] = Some(parent_row)`, updates `max_lane_used`, and routes along `new_lane`.

#### Step C: Compact & Materialize
After routing all parents for `row`, trailing `None` entries are popped from `active_lanes`. Once all rows complete:
- `nodes` are emitted with `row`, `lane`, `has_missing_parents`, and commit metadata.
- `edges` resolve `to_lane = edge.to_row.map(|tr| node_lanes[tr])`.
- `lane_count = max_lane_used + 1`.

### 1.4 Structural Graph Invariants

Verified continuously by `assert_graph_invariants` in `crates/repolens-core/tests/graph_integration.rs`:
- `nodes[i].row == i` for all rows; `nodes.len() == visible_commit_count`.
- Every `(node.row, node.lane)` pair is unique and satisfies `node.lane < lane_count`.
- For non-boundary edges, `to_row > from_row` and **no intermediate node** at `row` in `(from_row + 1)..to_row` occupies `edge.route_lane`.

---

## 2. Frontend Geometry & Projection (`src/features/graph/layout.ts`)

`computeGraphLayout(graph, overrides?)` transforms topological `(row, lane)` indices into deterministic SVG world coordinates.

### 2.1 Configuration & Palette

| Constant | Default Value | Purpose |
| --- | --- | --- |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.paddingX` | `28` px | Left/right padding around lane columns |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.paddingY` | `28` px | Top/bottom padding around commit rows |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.laneWidth` | `26` px | Horizontal spacing between adjacent lanes |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.rowHeight` | `42` px | Vertical stride per commit row |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.nodeRadius` | `5.5` px | Standard commit node circle radius |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.labelGap` | `22` px | Gap between rightmost lane and inline OID/labels |
| `DEFAULT_GRAPH_LAYOUT_CONFIG.labelWidth` | `480` px | Minimum label column width |
| `MIN_GRAPH_ZOOM` / `MAX_GRAPH_ZOOM` | `0.35` / `2.5` | Clamped viewport zoom bounds (`0.01` precision) |

`LANE_COLORS` cycles deterministically across 8 hex colors (`lane % 8`). Node color uses `getLaneColor(node.lane)`; edge color uses `getLaneColor(edge.isMergeEdge ? edge.routeLane : edge.fromLane)`.

### 2.2 Node Positioning & Inline Label Metrics (`computeNodeLabelMetrics`)

- `x = config.paddingX + node.lane * config.laneWidth`
- `y = config.paddingY + node.row * config.rowHeight`
- `laneAreaWidth = config.paddingX * 2 + (Math.max(1, graph.laneCount) - 1) * config.laneWidth`
- `labelStartX = laneAreaWidth + config.labelGap`
- **Inline label layout**: Places `shortOid` (min 64px width), up to **2** decoration pills (truncated to 22 chars via `truncateGraphText`), an optional `+N` overflow badge if `decorations.length > 2`, and the commit summary (truncated to 52 chars). Character widths are estimated deterministically via `estimateGraphTextWidth` (handling monospace vs proportional ASCII/CJK glyphs) to compute `contentWidth` without DOM reflow measurement.

### 2.3 SVG Edge Path Generation (`buildEdgeSvgPath`)

Four geometric path modes are generated (coordinates rounded to `0.1` px via `round1`):

1. **Boundary Stub (`edge.isBoundary || edge.toRow === null || edge.toLane === null`)**:
   - Tracks `verticalDownOccupied` (`"${fromRow}:${fromLane}"` for non-boundary edges where `routeLane === fromLane`) and `boundaryCounts`.
   - When `boundarySlot <= 0`: straight downward stub `L fromX (fromY + rowHeight * 0.72)`.
   - When `boundarySlot > 0` (e.g., a shallow/truncated merge commit whose first parent goes straight down while a second parent is missing): fans out to `endX = fromX + boundarySlot * (laneWidth * 0.62)` via a smooth cubic Bezier `C`.
2. **Straight Vertical (`fromLane === toLane && routeLane === fromLane`)**: Single line segment `M fromX fromY L toX toY`.
3. **Single-Row Transition (`toRow - fromRow <= 1`)**: Smooth symmetric cubic Bezier S-curve across `midY = (fromY + toY) / 2`.
4. **Multi-Row Routed Edge (`toRow - fromRow > 1`)**:
   - If `routeLane !== fromLane`, curves out to `routeX` over the first `rowHeight` via cubic Bezier `C`.
   - Travels vertically down `routeX` (`L`) to `endStraightY` (`toY - rowHeight` when `routeLane !== toLane`, else `toY`).
   - If `routeLane !== toLane`, curves smoothly back into `(toX, toY)` via cubic Bezier `C`.

### 2.4 Viewport Math & Row/Edge Virtualization

- **`clampViewport`**: Constrains `zoom` to `[0.35, 2.5]` and prevents panning completely off-canvas using `scaledW = layout.contentWidth * zoom` and `scaledH = layout.contentHeight * zoom`.
- **`zoomAtPoint`**: Computes world point `(anchorX - panX) / prevZoom` before applying `nextZoom` so wheel/cursor zoom anchors accurately under the pointer.
- **`computeFitViewport`**: Fits `laneAreaWidth + 360` horizontally within the container (clamped to max `1.1` zoom) instead of shrinking 2,000-row histories vertically to unreadable dots; includes `contentHeight` fit only when `nodes.length <= 12`.
- **`panToNode`**: Adjusts `panX`/`panY` only if the target node falls outside safe screen margins (`marginLeft`, `marginRight`, `marginTop`, `marginBottom`).
- **`sliceVisibleGraph(layout, viewport, containerHeight, overscanRows = 8)`**:
  - Converts screen top/bottom `[0, containerHeight]` into world Y coordinates `[-panY / zoom, (containerHeight - panY) / zoom]`.
  - Computes `startRow = Math.max(0, rawStart - overscanRows)` and `endRow = Math.min(nodes.length - 1, rawEnd + overscanRows)`.
  - Slices `nodes` to `[startRow, endRow]` and retains every edge spanning the visible window (`item.maxRow >= startRow && item.minRow <= endRow`), ensuring long vertical edges connecting off-screen ancestors/descendants stay rendered cleanly.

---

## 3. Interactive SVG Canvas (`src/features/graph/CommitGraphCanvas.tsx`)

### 3.1 Virtualized DOM & Commit Visual Semantics

- **Transform container**: `<svg className="graph-svg">` renders a single `<g data-testid="commit-graph-transform" transform="translate(...) scale(...)">` containing:
  1. Vertical dashed lane guide lines (`0..laneCount - 1`).
  2. Visible edge `<path>` elements (dashed `4 4` with an open circle terminal marker for boundary edges) and search-match dimming (`opacity` `0.92` vs `0.22`).
  3. Virtualized node rows inside a `role="listbox"` container, each rendered as a `role="option"` `<g>` with distinct commit markers:
     - **Standard commit**: Filled/outlined circle (`r = 5.5`).
     - **Merge commit (`node.isMerge`)**: Double-ring glyph (outer circle `r = 6.8`, inner dot `r = 2.8`).
     - **Root commit (`node.isRoot`)**: Rounded square (`12x12`, `rx = 3`) with inner dot (`r = 2.4`).
- **External selection synchronization**: Watches `selectionSyncKey` (`nodes[0].oid`, `nodes.length`, `selectedCommitOid`) and invokes `panToNode` automatically when commits are selected via `CommitHistoryList`, parent jump buttons, or branch comparison links.
- **Container sizing**: Uses `ResizeObserver` on `containerRef` with `DEFAULT_VIEWPORT_SIZE = { width: 760, height: 420 }`.

### 3.2 Pan, Zoom & Match Navigation

- **Wheel input**: Registers a **non-passive** native `'wheel'` listener (`{ passive: false }`) on `containerRef` so `event.preventDefault()` suppresses outer page scrolling and browser pinch-zoom:
  - `Ctrl + Wheel` or `Cmd + Wheel`: Cursor-anchored zoom (`factor = deltaY < 0 ? 1.12 : 0.89`).
  - Plain `Wheel` / `Shift + Wheel`: Smooth vertical/horizontal viewport panning (`shiftKey` maps `deltaY` to horizontal pan).
- **Pointer drag panning**: Left-button drag (`onPointerDown`/`Move`/`Up`/`Cancel`) begins panning once pointer displacement exceeds `4` px (`Math.hypot(dx, dy) > 4`), captures the pointer via `setPointerCapture`, and sets `didDragRef` so releasing the mouse does not trigger row click selection.
- **Toolbar controls**: Provides Zoom Out (`-`), Zoom Readout (`%`), Zoom In (`+`), Fit View, Center Selected Commit, Reset (`0`), and client-side search match steppers (`Previous match` / `Next match` cycling `orderedMatchingOids`).

### 3.3 Accessibility & Keyboard Navigation

- **Accessible node descriptions**: `buildNodeAriaLabel(node)` announces `shortOid`, `summary`, `lane`, `row`, merge parent count, root/boundary flags, and attached references.
- **Roving `tabIndex` across virtualized rows**: `rovingFallbackOid` assigns `tabIndex={0}` to the selected node if visible in `visibleSlice.nodes` (or the first visible node otherwise) and `tabIndex={-1}` to all other options.
- **Keyboard shortcuts (`handleGraphKeyDown`)**:
  - `ArrowDown` / `ArrowUp`: Moves selection to next/previous row.
  - `Home` / `End`: Jumps to row `0` or `layout.nodes.length - 1`.
  - When a keyboard jump targets a node outside the current virtualized DOM slice, `pendingFocusOidRef` stores the target OID; a `useEffect` watching `visibleSlice.nodes` focuses the `<g>` element as soon as `panToNode` brings it into the rendered window.
  - `+` / `=`, `-` / `_`, `0`: Zoom in, zoom out, and reset viewport.
  - `Enter` / `Space`: Selects the currently focused option.
