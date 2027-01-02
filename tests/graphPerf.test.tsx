import { Profiler } from 'react';
import { fireEvent, render, screen, within } from '@testing-library/react';
import { describe, expect, it, vi } from 'vitest';
import { CommitGraphCanvas } from '../src/features/graph/CommitGraphCanvas';
import {
  DEFAULT_GRAPH_LAYOUT_CONFIG,
  EDGE_BUCKET_SIZE,
  computeGraphLayout,
  estimateGraphTextWidth,
  sliceVisibleGraph,
  truncateGraphText,
  type GraphLayout,
} from '../src/features/graph/layout';
import type { CommitGraph, GraphEdge, GraphNode, ReferenceDecoration } from '../src/types/repository';

function referenceEstimateWidth(text: string, fontSize: number, isMono: boolean): number {
  if (isMono) {
    return text.length * (fontSize * 0.62);
  }
  let width = 0;
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp > 0x2e7f) {
      width += fontSize * 0.98;
    } else if ('ilIjtfr1.,:;-/|! '.includes(ch)) {
      width += fontSize * 0.38;
    } else if ('MWOQGDHNU@%&'.includes(ch)) {
      width += fontSize * 0.78;
    } else if (ch >= 'A' && ch <= 'Z') {
      width += fontSize * 0.68;
    } else {
      width += fontSize * 0.56;
    }
  }
  return width;
}

function buildSyntheticGraph(
  nodeCount: number,
  options: { laneCount?: number; hasMore?: boolean } = {},
): CommitGraph {
  const laneCount = options.laneCount ?? 6;
  const hasMore = options.hasMore ?? false;
  const nodes: GraphNode[] = new Array<GraphNode>(nodeCount);
  const edges: GraphEdge[] = [];

  const oids = new Array<string>(nodeCount);
  for (let i = 0; i < nodeCount; i += 1) {
    oids[i] = String(i + 1).padStart(40, '0');
  }

  for (let row = 0; row < nodeCount; row += 1) {
    const oid = oids[row]!;
    const isMerge = row > 0 && row % 24 === 0 && row + 2 < nodeCount;
    const isBranchTip = !isMerge && row % 12 === 6;
    const lane = isMerge ? 0 : isBranchTip ? 1 + ((row / 12) % Math.max(1, laneCount - 1)) : 0;
    const nextOid = row + 1 < nodeCount ? oids[row + 1]! : null;
    const sideParentOid = isMerge ? oids[row + 2]! : null;
    const parentOids = nextOid
      ? sideParentOid
        ? [nextOid, sideParentOid]
        : [nextOid]
      : [];

    const decorations: ReferenceDecoration[] = [];
    if (row === 0) {
      decorations.push({
        fullName: 'refs/heads/main',
        name: 'main',
        kind: 'localBranch',
        isHead: true,
      });
    } else if (row % 250 === 0) {
      decorations.push({
        fullName: `refs/tags/v0.${row / 250}.0`,
        name: `v0.${row / 250}.0`,
        kind: 'tag',
        isHead: false,
      });
    } else if (isBranchTip && row % 48 === 6) {
      decorations.push({
        fullName: `refs/heads/feat/slice-${row}`,
        name: `feat/slice-${row}`,
        kind: 'localBranch',
        isHead: false,
      });
    }

    const isLast = row === nodeCount - 1;
    nodes[row] = {
      oid,
      shortOid: oid.slice(0, 7),
      summary: isMerge
        ? `Merge branch feat/slice-${row} into main (#${row})`
        : `Commit #${row} — synthetic graph benchmark entry`,
      authorName: row % 3 === 0 ? 'Alice' : row % 3 === 1 ? 'Waiz' : 'Bob',
      authorTimestamp: 1_700_000_000 - row * 60,
      parentOids,
      lane,
      row,
      isRoot: !hasMore && isLast,
      isMerge,
      hasMissingParents: hasMore && isLast,
      decorations,
    };

    if (nextOid) {
      const nextIsMerge = row + 1 > 0 && (row + 1) % 24 === 0 && row + 3 < nodeCount;
      const nextIsBranch = !nextIsMerge && (row + 1) % 12 === 6;
      const toLane = nextIsMerge
        ? 0
        : nextIsBranch
          ? 1 + (((row + 1) / 12) % Math.max(1, laneCount - 1))
          : 0;
      edges.push({
        fromOid: oid,
        toOid: nextOid,
        fromRow: row,
        fromLane: lane,
        toRow: row + 1,
        toLane,
        routeLane: lane,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      });
    }

    if (sideParentOid) {
      const sideLane = 1 + ((row / 24) % Math.max(1, laneCount - 1));
      edges.push({
        fromOid: oid,
        toOid: sideParentOid,
        fromRow: row,
        fromLane: lane,
        toRow: row + 2,
        toLane: 0,
        routeLane: sideLane,
        parentIndex: 1,
        isMergeEdge: true,
        isBoundary: false,
      });
    }
  }

  // Add long-lived spanning branch edges across the history
  const spanSpecs: Array<[number, number, number]> = [
    [5, Math.max(10, Math.floor(nodeCount * 0.45)), Math.min(laneCount - 1, 3)],
    [18, Math.max(25, Math.floor(nodeCount * 0.85)), Math.min(laneCount - 1, 4)],
    [Math.floor(nodeCount * 0.1), Math.max(Math.floor(nodeCount * 0.15), nodeCount - 15), Math.min(laneCount - 1, 5)],
  ];
  for (const [fromRow, toRow, routeLane] of spanSpecs) {
    if (fromRow < nodeCount && toRow < nodeCount && fromRow < toRow) {
      edges.push({
        fromOid: oids[fromRow]!,
        toOid: oids[toRow]!,
        fromRow,
        fromLane: nodes[fromRow]!.lane,
        toRow,
        toLane: nodes[toRow]!.lane,
        routeLane,
        parentIndex: 1,
        isMergeEdge: true,
        isBoundary: false,
      });
    }
  }

  if (hasMore && nodeCount > 0) {
    const lastIdx = nodeCount - 1;
    edges.push({
      fromOid: oids[lastIdx]!,
      toOid: 'f'.repeat(40),
      fromRow: lastIdx,
      fromLane: nodes[lastIdx]!.lane,
      toRow: null,
      toLane: null,
      routeLane: nodes[lastIdx]!.lane,
      parentIndex: 0,
      isMergeEdge: false,
      isBoundary: true,
    });
  }

  return {
    nodes,
    edges,
    references: {
      head: {
        kind: 'attached',
        fullName: 'refs/heads/main',
        shorthand: 'main',
        oid: oids[0] ?? '',
      },
      localBranches: [],
      remoteBranches: [],
      tags: [],
    },
    visibleCommitCount: nodeCount,
    historyTruncated: hasMore,
    historyLimit: Math.max(2000, nodeCount),
    hasMore,
    missingParentIds: hasMore ? ['f'.repeat(40)] : [],
    isEmpty: nodeCount === 0,
    laneCount: nodeCount === 0 ? 0 : laneCount,
  };
}

describe('graph layout & canvas 10k virtualization performance', () => {
  it('matches brute-force edge slicing across bucket boundaries and preserves exact text metrics', () => {
    const graph = buildSyntheticGraph(2000, { hasMore: true });
    const layout = computeGraphLayout(graph);

    expect(EDGE_BUCKET_SIZE).toBe(32);
    expect(layout.edgeBuckets).toBeDefined();
    expect(layout.edgeBuckets?.length).toBe(Math.ceil(2000 / EDGE_BUCKET_SIZE));

    const layoutNoBuckets: GraphLayout = {
      ...layout,
      edgeBuckets: undefined,
    };

    for (let step = 0; step < 40; step += 1) {
      const targetRow = Math.min(1999, Math.floor((step / 39) * 1999));
      const panY = -(targetRow * DEFAULT_GRAPH_LAYOUT_CONFIG.rowHeight);
      const viewport = { zoom: 1, panX: 0, panY };

      const indexedSlice = sliceVisibleGraph(layout, viewport, 420, 8);
      const fallbackSlice = sliceVisibleGraph(layoutNoBuckets, viewport, 420, 8);

      expect(indexedSlice.startRow).toBe(fallbackSlice.startRow);
      expect(indexedSlice.endRow).toBe(fallbackSlice.endRow);
      expect(indexedSlice.nodes).toEqual(fallbackSlice.nodes);

      const indexedIds = indexedSlice.edges.map((e) => e.id);
      const uniqueIndexedIds = new Set(indexedIds);
      expect(uniqueIndexedIds.size).toBe(indexedIds.length);
      expect(uniqueIndexedIds).toEqual(new Set(fallbackSlice.edges.map((e) => e.id)));
    }

    const samples = [
      'Implement deterministic lane layout (v0.3.0)',
      'MWOQGDHNU@%& ilIjtfr1.,:;-/|! abcxyz0123456789',
      'CJK 日本語テスト 🚀 surrogate pair check',
      '   ',
    ];
    for (const sample of samples) {
      expect(estimateGraphTextWidth(sample, 12.5, false)).toBeCloseTo(
        referenceEstimateWidth(sample, 12.5, false),
        10,
      );
      expect(estimateGraphTextWidth(sample, 11.5, true)).toBeCloseTo(
        referenceEstimateWidth(sample, 11.5, true),
        10,
      );
    }
    expect(truncateGraphText('🚀'.repeat(60), 52)).toBe(`${'🚀'.repeat(51)}…`);
    expect(truncateGraphText('   ', 52)).toBe('(no commit message)');
  });

  it('computes 2k and 10k layouts quickly and slices 100 pan steps on 10k nodes in sub-millisecond average time', () => {
    const graph2k = buildSyntheticGraph(2000);
    const graph10k = buildSyntheticGraph(10000);

    const t0 = performance.now();
    const layout2k = computeGraphLayout(graph2k);
    const layout2kMs = performance.now() - t0;

    const t1 = performance.now();
    const layout10k = computeGraphLayout(graph10k);
    const layout10kMs = performance.now() - t1;

    expect(layout2k.nodes).toHaveLength(2000);
    expect(layout10k.nodes).toHaveLength(10000);
    expect(layout10k.edges.length).toBeGreaterThan(10000);

    const steps = 100;
    const maxPanY = (layout10k.nodes.length - 1) * DEFAULT_GRAPH_LAYOUT_CONFIG.rowHeight;
    let maxVisibleNodes = 0;
    let maxVisibleEdges = 0;

    const s0 = performance.now();
    for (let i = 0; i < steps; i += 1) {
      const panY = -Math.round((i / (steps - 1)) * maxPanY);
      const slice = sliceVisibleGraph(layout10k, { zoom: 1, panX: 0, panY }, 420, 8);
      if (slice.nodes.length > maxVisibleNodes) {
        maxVisibleNodes = slice.nodes.length;
      }
      if (slice.edges.length > maxVisibleEdges) {
        maxVisibleEdges = slice.edges.length;
      }
      expect(slice.nodes.length).toBeGreaterThan(0);
      expect(slice.nodes.length).toBeLessThanOrEqual(60);
      expect(slice.edges.length).toBeLessThanOrEqual(150);
    }
    const slice100Ms = performance.now() - s0;
    const avgSliceMs = slice100Ms / steps;

    console.info(
      `[graphPerf] computeGraphLayout(2k)=${layout2kMs.toFixed(2)}ms | computeGraphLayout(10k)=${layout10kMs.toFixed(2)}ms | sliceVisibleGraph(10k x 100)=${slice100Ms.toFixed(2)}ms (avg ${avgSliceMs.toFixed(4)}ms/step, maxNodes=${maxVisibleNodes}, maxEdges=${maxVisibleEdges})`,
    );

    expect(layout2kMs).toBeLessThan(1000);
    expect(layout10kMs).toBeLessThan(2500);
    expect(avgSliceMs).toBeLessThan(1.0);
  });

  it('virtualizes 10,000-node CommitGraphCanvas in jsdom with <= 60 option DOM nodes, memoized sub-row pan, RAF drag, and O(1) keyboard nav', () => {
    const graph10k = buildSyntheticGraph(10000);
    const onSelectCommit = vi.fn();

    const onRender = vi.fn();
    const r0 = performance.now();
    const { rerender } = render(
      <Profiler id="graph-10k" onRender={onRender}>
        <CommitGraphCanvas
          graph={graph10k}
          selectedCommitOid={graph10k.nodes[0]!.oid}
          matchingCommitOids={null}
          isListVisible={true}
          onSelectCommit={onSelectCommit}
        />
      </Profiler>,
    );
    const render10kMs = performance.now() - r0;

    const listbox = screen.getByRole('listbox', { name: 'Commit graph nodes' });
    const initialOptions = within(listbox).getAllByRole('option');
    const edgeLayer = screen.getByTestId('commit-graph-edges');
    const initialEdgeCount = edgeLayer.querySelectorAll('.graph-edge-path').length;

    console.info(
      `[graphPerf] CommitGraphCanvas initial render(10k)=${render10kMs.toFixed(2)}ms | domOptions=${initialOptions.length} | domEdges=${initialEdgeCount}`,
    );

    expect(initialOptions.length).toBeGreaterThan(0);
    expect(initialOptions.length).toBeLessThanOrEqual(60);
    expect(initialEdgeCount).toBeGreaterThan(0);
    expect(initialEdgeCount).toBeLessThanOrEqual(150);

    const viewport = screen.getByTestId('commit-graph-viewport');
    const transformGroup = screen.getByTestId('commit-graph-transform');

    // Sub-row wheel pan keeps the exact same visible window and preserves unchanged row DOM nodes
    const row0Before = within(listbox).getByRole('option', { name: /Commit #0\b/i });
    const row2Before = within(listbox).getByRole('option', { name: /Commit #2\b/i });
    fireEvent.wheel(viewport, { deltaY: 4 });
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, -4) scale(1)');
    expect(within(listbox).getByRole('option', { name: /Commit #0\b/i })).toBe(row0Before);
    expect(within(listbox).getByRole('option', { name: /Commit #2\b/i })).toBe(row2Before);

    // Deep wheel scroll down ~1,000 rows updates DOM cleanly and remains strictly virtualized
    fireEvent.wheel(viewport, { deltaY: 42000 });
    expect(transformGroup.getAttribute('transform')).toBe('translate(0, -42004) scale(1)');
    const deepOptions = within(listbox).getAllByRole('option');
    expect(deepOptions.length).toBeGreaterThan(0);
    expect(deepOptions.length).toBeLessThanOrEqual(60);
    expect(within(listbox).queryByRole('option', { name: /Commit #0\b/i })).not.toBeInTheDocument();
    expect(
      within(listbox).getByRole('option', { name: /Commit #1000\b/i }),
    ).toBeInTheDocument();
    expect(edgeLayer.querySelectorAll('.graph-edge-path').length).toBeLessThanOrEqual(150);

    // Rapid pointerMove events update transformGroupRef directly with 0 synchronous React re-renders,
    // then pointerUp flushes React viewport state synchronously.
    onRender.mockClear();
    fireEvent.pointerDown(viewport, { button: 0, pointerId: 7, clientX: 300, clientY: 200 });
    fireEvent.pointerMove(viewport, { pointerId: 7, clientX: 290, clientY: 180 });
    fireEvent.pointerMove(viewport, { pointerId: 7, clientX: 280, clientY: 150 });
    fireEvent.pointerMove(viewport, { pointerId: 7, clientX: 270, clientY: 120 });
    expect(onRender).not.toHaveBeenCalled();
    expect(transformGroup.getAttribute('transform')).toBe('translate(-30, -42084) scale(1)');
    fireEvent.pointerUp(viewport, { pointerId: 7, clientX: 270, clientY: 120 });
    expect(onRender).toHaveBeenCalledTimes(1);
    expect(transformGroup.getAttribute('transform')).toBe('translate(-30, -42084) scale(1)');
    expect(within(listbox).getAllByRole('option').length).toBeLessThanOrEqual(60);

    // O(1) keyboard navigation on 10,000 nodes (End -> row 9999, Home -> row 0)
    fireEvent.keyDown(listbox, { key: 'End' });
    expect(onSelectCommit).toHaveBeenLastCalledWith(graph10k.nodes[9999]!.oid);
    rerender(
      <Profiler id="graph-10k" onRender={onRender}>
        <CommitGraphCanvas
          graph={graph10k}
          selectedCommitOid={graph10k.nodes[9999]!.oid}
          matchingCommitOids={null}
          isListVisible={true}
          onSelectCommit={onSelectCommit}
        />
      </Profiler>,
    );
    expect(
      within(listbox).getByRole('option', { name: /Commit #9999\b/i }),
    ).toHaveAttribute('aria-selected', 'true');
    expect(within(listbox).getAllByRole('option').length).toBeLessThanOrEqual(60);

    fireEvent.keyDown(listbox, { key: 'Home' });
    expect(onSelectCommit).toHaveBeenLastCalledWith(graph10k.nodes[0]!.oid);
  });

  it('preserves viewport pan/zoom and selectedCommitOid when graph grows from 2,000 to 4,000 nodes', () => {
    const graph4k = buildSyntheticGraph(4000, { hasMore: false });
    const graph2k: CommitGraph = {
      ...graph4k,
      nodes: graph4k.nodes.slice(0, 2000),
      edges: graph4k.edges.filter(
        (e) => e.fromRow < 2000 && (e.toRow === null || e.toRow < 2000),
      ),
      visibleCommitCount: 2000,
      historyTruncated: true,
      hasMore: true,
    };
    const selectedHeadOid = graph2k.nodes[0]!.oid;

    const { rerender } = render(
      <CommitGraphCanvas
        graph={graph2k}
        selectedCommitOid={selectedHeadOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={vi.fn()}
      />,
    );

    const viewport = screen.getByTestId('commit-graph-viewport');
    const transformGroup = screen.getByTestId('commit-graph-transform');

    fireEvent.click(screen.getByRole('button', { name: 'Zoom in graph' }));
    fireEvent.wheel(viewport, { deltaY: 21000 });
    const pannedTransform = transformGroup.getAttribute('transform');
    expect(pannedTransform).not.toBe('translate(0, 0) scale(1)');
    expect(screen.queryByRole('option', { name: /Commit #0\b/i })).not.toBeInTheDocument();

    // Incremental page merge expands graph from 2,000 -> 4,000 nodes with unchanged selectedCommitOid
    rerender(
      <CommitGraphCanvas
        graph={graph4k}
        selectedCommitOid={selectedHeadOid}
        matchingCommitOids={null}
        isListVisible={true}
        onSelectCommit={vi.fn()}
      />,
    );

    expect(screen.getByText(`${(4000).toLocaleString()} nodes`)).toBeInTheDocument();
    expect(transformGroup.getAttribute('transform')).toBe(pannedTransform);
    expect(screen.queryByRole('option', { name: /Commit #0\b/i })).not.toBeInTheDocument();
    expect(screen.getAllByRole('option').length).toBeLessThanOrEqual(60);
  });
});
