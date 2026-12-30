import { describe, expect, it } from 'vitest';
import {
  DEFAULT_GRAPH_LAYOUT_CONFIG,
  INITIAL_GRAPH_VIEWPORT,
  buildEdgeSvgPath,
  clampViewport,
  clampZoom,
  computeFitViewport,
  computeGraphLayout,
  panToNode,
  sliceVisibleGraph,
  zoomAtPoint,
} from '../src/features/graph/layout';
import type { CommitGraph, GraphEdge, GraphNode } from '../src/types/repository';

function makeGraph(nodeCount: number, laneCount = 2): CommitGraph {
  const nodes: GraphNode[] = [];
  const edges: GraphEdge[] = [];

  for (let row = 0; row < nodeCount; row += 1) {
    const oid = String(row + 1).padStart(40, '0');
    const parentOid = row + 1 < nodeCount ? String(row + 2).padStart(40, '0') : null;
    const lane = row % laneCount;
    nodes.push({
      oid,
      shortOid: oid.slice(0, 7),
      summary: `Commit ${row}`,
      authorName: 'Waiz',
      authorTimestamp: 1_700_000_000 - row * 60,
      parentOids: parentOid ? [parentOid] : [],
      lane,
      row,
      isRoot: parentOid === null,
      isMerge: false,
      hasMissingParents: false,
      decorations: [],
    });

    if (parentOid) {
      const nextLane = (row + 1) % laneCount;
      edges.push({
        fromOid: oid,
        toOid: parentOid,
        fromRow: row,
        fromLane: lane,
        toRow: row + 1,
        toLane: nextLane,
        routeLane: lane,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      });
    }
  }

  return {
    nodes,
    edges,
    references: {
      head: { kind: 'unborn', branchName: 'main' },
      localBranches: [],
      remoteBranches: [],
      tags: [],
    },
    visibleCommitCount: nodeCount,
    historyTruncated: false,
    historyLimit: 2000,
    missingParentIds: [],
    isEmpty: nodeCount === 0,
    laneCount: nodeCount === 0 ? 0 : laneCount,
  };
}

describe('graph layout module', () => {
  it('computes deterministic node positions and Bezier/straight/boundary SVG paths', () => {
    const graph: CommitGraph = {
      nodes: [
        {
          oid: 'a'.repeat(40),
          shortOid: 'aaaaaaa',
          summary: 'Merge',
          authorName: 'Waiz',
          authorTimestamp: 100,
          parentOids: ['b'.repeat(40), 'c'.repeat(40)],
          lane: 0,
          row: 0,
          isRoot: false,
          isMerge: true,
          hasMissingParents: false,
          decorations: [],
        },
        {
          oid: 'b'.repeat(40),
          shortOid: 'bbbbbbb',
          summary: 'Main',
          authorName: 'Waiz',
          authorTimestamp: 90,
          parentOids: ['d'.repeat(40)],
          lane: 0,
          row: 1,
          isRoot: false,
          isMerge: false,
          hasMissingParents: false,
          decorations: [],
        },
        {
          oid: 'c'.repeat(40),
          shortOid: 'ccccccc',
          summary: 'Side',
          authorName: 'Waiz',
          authorTimestamp: 80,
          parentOids: ['d'.repeat(40)],
          lane: 1,
          row: 2,
          isRoot: false,
          isMerge: false,
          hasMissingParents: true,
          decorations: [],
        },
      ],
      edges: [
        {
          fromOid: 'a'.repeat(40),
          toOid: 'b'.repeat(40),
          fromRow: 0,
          fromLane: 0,
          toRow: 1,
          toLane: 0,
          routeLane: 0,
          parentIndex: 0,
          isMergeEdge: false,
          isBoundary: false,
        },
        {
          fromOid: 'a'.repeat(40),
          toOid: 'c'.repeat(40),
          fromRow: 0,
          fromLane: 0,
          toRow: 2,
          toLane: 1,
          routeLane: 1,
          parentIndex: 1,
          isMergeEdge: true,
          isBoundary: false,
        },
        {
          fromOid: 'c'.repeat(40),
          toOid: 'd'.repeat(40),
          fromRow: 2,
          fromLane: 1,
          toRow: null,
          toLane: null,
          routeLane: 1,
          parentIndex: 0,
          isMergeEdge: false,
          isBoundary: true,
        },
      ],
      references: {
        head: { kind: 'unborn', branchName: null },
        localBranches: [],
        remoteBranches: [],
        tags: [],
      },
      visibleCommitCount: 3,
      historyTruncated: true,
      historyLimit: 3,
      missingParentIds: ['d'.repeat(40)],
      isEmpty: false,
      laneCount: 2,
    };

    const layout1 = computeGraphLayout(graph);
    const layout2 = computeGraphLayout(graph);
    expect(layout1).toEqual(layout2);

    expect(layout1.nodes[0]?.x).toBe(DEFAULT_GRAPH_LAYOUT_CONFIG.paddingX);
    expect(layout1.nodes[2]?.x).toBe(
      DEFAULT_GRAPH_LAYOUT_CONFIG.paddingX + DEFAULT_GRAPH_LAYOUT_CONFIG.laneWidth,
    );

    expect(layout1.edges[0]?.d).toMatch(/^M [\d.]+ [\d.]+ L [\d.]+ [\d.]+$/);
    expect(layout1.edges[1]?.d).toContain('C ');
    expect(layout1.edges[2]?.edge.isBoundary).toBe(true);

    const endConverge = buildEdgeSvgPath(
      {
        fromOid: 'x',
        toOid: 'y',
        fromRow: 0,
        fromLane: 1,
        toRow: 3,
        toLane: 0,
        routeLane: 1,
        parentIndex: 0,
        isMergeEdge: false,
        isBoundary: false,
      },
      DEFAULT_GRAPH_LAYOUT_CONFIG,
    );
    expect(endConverge.d).toContain('L ');
    expect(endConverge.d).toContain('C ');
  });

  it('clamps zoom/pan, preserves world anchor on zoomAtPoint, fits viewport, and pans to node', () => {
    const graph = makeGraph(40, 3);
    const layout = computeGraphLayout(graph);

    expect(clampZoom(0.1)).toBe(0.35);
    expect(clampZoom(5)).toBe(2.5);
    expect(clampZoom(Number.NaN)).toBe(1);

    const zoomed = zoomAtPoint(INITIAL_GRAPH_VIEWPORT, layout, 1.6, 200, 150, 800, 500);
    expect(zoomed.zoom).toBe(1.6);
    const worldXBefore = 200;
    const worldXAfter = (200 - zoomed.panX) / zoomed.zoom;
    expect(Math.abs(worldXAfter - worldXBefore)).toBeLessThan(1.5);

    const clamped = clampViewport({ zoom: 1, panX: 9999, panY: -999999 }, layout, 800, 500);
    expect(clamped.panX).toBeLessThanOrEqual(Math.max(24, 800 - layout.contentWidth));
    expect(clamped.panY).toBeGreaterThanOrEqual(500 - layout.contentHeight - 20);

    const fit = computeFitViewport(layout, 700, 420);
    expect(fit.zoom).toBeGreaterThanOrEqual(0.5);
    expect(fit.zoom).toBeLessThanOrEqual(1.1);

    const deepNode = layout.nodes[35]!;
    const panned = panToNode(INITIAL_GRAPH_VIEWPORT, layout, deepNode, 700, 420);
    const screenY = deepNode.y * panned.zoom + panned.panY;
    expect(screenY).toBeGreaterThanOrEqual(0);
    expect(screenY).toBeLessThanOrEqual(420);
  });

  it('virtualizes a 2,000-node graph to only visible rows and overlapping spanning edges', () => {
    const graph = makeGraph(2000, 3);
    // Add a long-lived edge spanning from row 5 down to row 1900
    graph.edges.push({
      fromOid: graph.nodes[5]!.oid,
      toOid: graph.nodes[1900]!.oid,
      fromRow: 5,
      fromLane: 2,
      toRow: 1900,
      toLane: 0,
      routeLane: 2,
      parentIndex: 1,
      isMergeEdge: true,
      isBoundary: false,
    });

    const layout = computeGraphLayout(graph);
    const topSlice = sliceVisibleGraph(layout, INITIAL_GRAPH_VIEWPORT, 420, 6);
    expect(topSlice.nodes.length).toBeLessThan(30);
    expect(topSlice.startRow).toBe(0);
    expect(topSlice.edges.some((e) => e.edge.fromRow === 5 && e.edge.toRow === 1900)).toBe(true);

    // Scroll to middle (row ~1000)
    const midPanY = -(1000 * DEFAULT_GRAPH_LAYOUT_CONFIG.rowHeight);
    const midSlice = sliceVisibleGraph(layout, { zoom: 1, panX: 0, panY: midPanY }, 420, 6);
    expect(midSlice.nodes.length).toBeLessThan(30);
    expect(midSlice.startRow).toBeGreaterThan(980);
    expect(midSlice.endRow).toBeLessThan(1030);
    // Long-lived spanning edge still stays rendered while passing through row 1000
    expect(midSlice.edges.some((e) => e.edge.fromRow === 5 && e.edge.toRow === 1900)).toBe(true);
  });

  it('expands contentWidth for wide branch pills, fans out overlapping boundary edges, and avoids row-0 pan bounce', () => {
    const graph: CommitGraph = {
      nodes: [
        {
          oid: 'a'.repeat(40),
          shortOid: 'aaaaaaa',
          summary: 'Implement comprehensive deterministic layout for very wide branch decorations and labels',
          authorName: 'Waiz',
          authorTimestamp: 100,
          parentOids: ['b'.repeat(40), 'c'.repeat(40)],
          lane: 0,
          row: 0,
          isRoot: false,
          isMerge: true,
          hasMissingParents: true,
          decorations: [
            {
              fullName: 'refs/heads/feature/very-long-branch-name-one',
              name: 'feature/very-long-branch-name-one',
              kind: 'localBranch',
              isHead: true,
            },
            {
              fullName: 'refs/heads/release/very-long-branch-name-two',
              name: 'release/very-long-branch-name-two',
              kind: 'localBranch',
              isHead: false,
            },
            {
              fullName: 'refs/tags/v1.0.0',
              name: 'v1.0.0',
              kind: 'tag',
              isHead: false,
            },
          ],
        },
      ],
      edges: [
        {
          fromOid: 'a'.repeat(40),
          toOid: 'b'.repeat(40),
          fromRow: 0,
          fromLane: 0,
          toRow: null,
          toLane: null,
          routeLane: 0,
          parentIndex: 0,
          isMergeEdge: false,
          isBoundary: true,
        },
        {
          fromOid: 'a'.repeat(40),
          toOid: 'c'.repeat(40),
          fromRow: 0,
          fromLane: 0,
          toRow: null,
          toLane: null,
          routeLane: 0,
          parentIndex: 1,
          isMergeEdge: true,
          isBoundary: true,
        },
      ],
      references: {
        head: { kind: 'unborn', branchName: null },
        localBranches: [],
        remoteBranches: [],
        tags: [],
      },
      visibleCommitCount: 1,
      historyTruncated: true,
      historyLimit: 1,
      missingParentIds: ['b'.repeat(40), 'c'.repeat(40)],
      isEmpty: false,
      laneCount: 1,
    };

    const layout = computeGraphLayout(graph);
    expect(layout.contentWidth).toBeGreaterThan(layout.labelStartX + DEFAULT_GRAPH_LAYOUT_CONFIG.labelWidth);
    expect(layout.contentWidth).toBeGreaterThanOrEqual(layout.nodes[0]!.labelMetrics.rowRightX);

    // Two boundary edges from the same commit must render distinct SVG stubs instead of stacking
    expect(layout.edges[0]?.toX).not.toBe(layout.edges[1]?.toX);
    expect(layout.edges[0]?.d).not.toBe(layout.edges[1]?.d);

    // Row 0 already inside initial viewport does not shift off (0, 0)
    const pannedRow0 = panToNode(INITIAL_GRAPH_VIEWPORT, layout, layout.nodes[0]!, 760, 420);
    expect(pannedRow0).toEqual(INITIAL_GRAPH_VIEWPORT);

    // zoomAtPoint normalizes stale out-of-bounds panY before computing anchor
    const staleZoomed = zoomAtPoint(
      { zoom: 1, panX: 0, panY: -99999 },
      layout,
      1.2,
      200,
      150,
      760,
      420,
    );
    expect(staleZoomed.panY).toBeGreaterThanOrEqual(-50);

    // Wide multi-lane graph fit allows zooming below 0.5 down to MIN_GRAPH_ZOOM (0.35)
    const wideLayout = computeGraphLayout(makeGraph(20, 26));
    const wideFit = computeFitViewport(wideLayout, 440, 320);
    expect(wideFit.zoom).toBeLessThan(0.5);
    expect(wideFit.zoom).toBeGreaterThanOrEqual(0.35);
  });
});
